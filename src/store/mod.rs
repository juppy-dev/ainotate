pub mod note;
pub mod project;

use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use jiff::Zoned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{geom::Rect, imaging::PreparedImages};

use self::{
    note::{FollowUp, Frontmatter, Kind, Note, Source, Status, Target, Viewport},
    project::{ensure_git_exclude, project_root},
};

pub struct NoteMeta {
    pub url: Option<String>,
    pub app: Option<String>,
    pub viewport: Option<Viewport>,
    pub color_scheme: Option<String>,
    pub reduced_motion: Option<bool>,
    pub crop: Rect,
    pub target: Option<Target>,
    pub source: Option<Source>,
}

pub struct NewNote {
    pub kind: Kind,
    pub text: String,
    pub meta: NoteMeta,
    pub images: PreparedImages,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct NoteFiles {
    pub dir: PathBuf,
    pub note: PathBuf,
    pub crop: PathBuf,
    pub context: PathBuf,
    pub viewport: PathBuf,
    pub after: Option<PathBuf>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NoteSummary {
    pub id: u32,
    pub status: Status,
    pub kind: Kind,
    pub first_line: String,
    pub url: Option<String>,
    pub source: Option<Source>,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("note {0} was not found")]
    NotFound(u32),
    #[error("Note {id} is {from:?}. This action is unavailable.")]
    InvalidTransition { id: u32, from: Status },
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("{0}")]
    Format(String),
}

#[derive(Deserialize, Serialize)]
struct State {
    next_id: u64,
}

#[derive(Debug)]
pub struct NoteStore {
    root: PathBuf,
    storage: PathBuf,
}

impl NoteStore {
    pub fn open(root: &Path) -> Result<Self, StoreError> {
        Self::open_root(&project_root(root))
    }

    pub(crate) fn open_root(root: &Path) -> Result<Self, StoreError> {
        fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        if root.join(".git").try_exists()? {
            ensure_git_exclude(&root)?;
        }
        let storage = root.join(".ainotate");
        let store = Self { root, storage };
        ensure_private_dir(&store.storage)?;
        ensure_private_dir(&store.notes_dir())?;
        ensure_private_dir(&store.archive_dir())?;
        let _lock = store.lock()?;
        if !store.state_path().try_exists()? {
            store.write_state(store.next_available_id()?)?;
        }
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn notes_dir(&self) -> PathBuf {
        self.storage.join("notes")
    }

    pub fn create(&self, new_note: NewNote) -> Result<u32, StoreError> {
        let _lock = self.lock()?;
        let state: State = serde_json::from_slice(&fs::read(self.state_path())?)
            .map_err(|error| StoreError::Format(format!("invalid state.json: {error}")))?;
        let next_id = state.next_id.max(self.next_available_id()?);
        let id = u32::try_from(next_id)
            .map_err(|_| StoreError::Format("note IDs are exhausted".into()))?;
        // Reserve the ID before writing files so an interrupted capture cannot reuse it.
        self.write_state(next_id + 1)?;

        let NewNote {
            kind,
            text,
            meta,
            images,
        } = new_note;
        let note = Note {
            front: Frontmatter {
                id,
                status: Status::Open,
                kind,
                created: Zoned::now().strftime("%Y-%m-%dT%H:%M:%S%:z").to_string(),
                url: meta.url,
                app: meta.app,
                viewport: meta.viewport,
                color_scheme: meta.color_scheme,
                reduced_motion: meta.reduced_motion,
                crop: meta.crop,
                target: meta.target,
                source: meta.source,
                after_skipped: None,
            },
            text,
            agent: None,
            follow_ups: Vec::new(),
        };

        let notes_dir = self.notes_dir();
        let staging = notes_dir.join(format!(".pending-{id:04}"));
        DirBuilder::new().mode(0o700).create(&staging)?;
        let result = (|| {
            write_private(&staging.join("note.md"), note.render().as_bytes())?;
            write_private(&staging.join("crop.png"), &images.crop_png)?;
            write_private(&staging.join("context.png"), &images.context_png)?;
            write_private(&staging.join("viewport.png"), &images.viewport_png)?;
            fs::rename(&staging, notes_dir.join(format!("{id:04}")))
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(staging);
        }
        result?;
        Ok(id)
    }

    pub fn list(&self, statuses: &[Status]) -> Result<Vec<NoteSummary>, StoreError> {
        Ok(self
            .entries(statuses)?
            .into_iter()
            .map(|(note, _)| NoteSummary {
                id: note.front.id,
                status: note.front.status,
                kind: note.front.kind,
                first_line: note.text.lines().next().unwrap_or_default().into(),
                url: note.front.url,
                source: note.front.source,
            })
            .collect())
    }

    pub(crate) fn entries(
        &self,
        statuses: &[Status],
    ) -> Result<Vec<(Note, NoteFiles)>, StoreError> {
        let _lock = self.read_lock()?;
        let mut notes = Vec::new();
        for (dir, include) in [
            (self.notes_dir(), !statuses.is_empty()),
            (self.archive_dir(), statuses.contains(&Status::Closed)),
        ] {
            if !include {
                continue;
            }
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let Some(id) = directory_id(&entry, false)? else {
                    continue;
                };
                let Some((note, files)) = read_note(entry.path(), id)? else {
                    continue;
                };
                if statuses.contains(&note.front.status) {
                    notes.push((note, files));
                }
            }
        }
        notes.sort_by_key(|(note, _)| note.front.id);
        Ok(notes)
    }

    pub fn get(&self, id: u32) -> Result<(Note, NoteFiles), StoreError> {
        let _lock = self.read_lock()?;
        self.read(id)
    }

    fn read(&self, id: u32) -> Result<(Note, NoteFiles), StoreError> {
        for parent in [self.notes_dir(), self.archive_dir()] {
            if let Some(note) = read_note(parent.join(format!("{id:04}")), id)? {
                return Ok(note);
            }
        }
        Err(StoreError::NotFound(id))
    }

    pub fn resolve(&self, id: u32, summary: &str) -> Result<Status, StoreError> {
        let _lock = self.lock()?;
        let (mut note, files) = self.read(id)?;
        if !matches!(note.front.status, Status::Open | Status::Reopened) {
            return Err(StoreError::InvalidTransition {
                id,
                from: note.front.status,
            });
        }
        note.front.status = Status::Resolved;
        note.agent = Some(summary.into());
        replace_private(&files.note, note.render().as_bytes())?;
        Ok(note.front.status)
    }

    /// Stores a resolved note's after-image, or why it has none, replacing the last round's.
    pub fn record_after(&self, id: u32, after: Result<&[u8], &str>) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        let (mut note, files) = self.read(id)?;
        if note.front.status != Status::Resolved {
            return Err(StoreError::InvalidTransition {
                id,
                from: note.front.status,
            });
        }
        let path = files.dir.join("after.png");
        match after {
            Ok(png) => replace_private(&path, png)?,
            Err(_) => match fs::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            },
        }
        note.front.after_skipped = after.err().map(str::to_owned);
        Ok(replace_private(&files.note, note.render().as_bytes())?)
    }

    /// Replaces an open note's selection and the images cut from its saved viewport.
    pub fn recrop(
        &self,
        id: u32,
        crop: Rect,
        crop_png: &[u8],
        context_png: &[u8],
    ) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        let (mut note, files) = self.read(id)?;
        if !matches!(note.front.status, Status::Open | Status::Reopened) {
            return Err(StoreError::InvalidTransition {
                id,
                from: note.front.status,
            });
        }
        replace_private(&files.crop, crop_png)?;
        replace_private(&files.context, context_png)?;
        note.front.crop = crop;
        Ok(replace_private(&files.note, note.render().as_bytes())?)
    }

    pub fn edit_text(&self, id: u32, original: &str, text: &str) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        let (mut note, files) = self.read(id)?;
        if !matches!(note.front.status, Status::Open | Status::Reopened) {
            return Err(StoreError::InvalidTransition {
                id,
                from: note.front.status,
            });
        }
        if note.text != original {
            return Err(StoreError::Format(
                "The note changed while you were editing. Open it again to see the latest text."
                    .into(),
            ));
        }
        note.text = text.into();
        Ok(replace_private(&files.note, note.render().as_bytes())?)
    }

    pub fn reopen(&self, id: u32, follow_up: &str) -> Result<(), StoreError> {
        let follow_up = follow_up.trim();
        if follow_up.is_empty() {
            return Err(StoreError::Format(
                "Add a follow-up before reopening the note.".into(),
            ));
        }
        let _lock = self.lock()?;
        let (mut note, files) = self.read(id)?;
        if note.front.status != Status::Resolved {
            return Err(StoreError::InvalidTransition {
                id,
                from: note.front.status,
            });
        }
        note.front.status = Status::Reopened;
        note.follow_ups.push(FollowUp {
            at: Zoned::now().strftime("%Y-%m-%dT%H:%M:%S%:z").to_string(),
            text: follow_up.into(),
        });
        Ok(replace_private(&files.note, note.render().as_bytes())?)
    }

    pub fn close(&self, id: u32) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        let (note, _) = self.read(id)?;
        if note.front.status != Status::Resolved {
            return Err(StoreError::InvalidTransition {
                id,
                from: note.front.status,
            });
        }
        if self.archive_dir().join(format!("{id:04}")).try_exists()? {
            return Err(StoreError::Format(format!(
                "An archive folder for note {id} already exists."
            )));
        }
        // Carry the close across a quit between updating Markdown and moving its images.
        replace_private(&self.storage.join(".closing"), &id.to_le_bytes())?;
        self.finish_pending_close()
    }

    /// Hands an open or reopened note's folder to `trash`, which must move it out of the store.
    pub fn delete(
        &self,
        id: u32,
        trash: impl FnOnce(&Path) -> io::Result<()>,
    ) -> Result<(), StoreError> {
        let _lock = self.lock()?;
        let (note, files) = self.read(id)?;
        if !matches!(note.front.status, Status::Open | Status::Reopened) {
            return Err(StoreError::InvalidTransition {
                id,
                from: note.front.status,
            });
        }
        Ok(trash(&files.dir)?)
    }

    fn finish_pending_close(&self) -> Result<(), StoreError> {
        let marker = self.storage.join(".closing");
        let bytes = match fs::read(&marker) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            result => result?,
        };
        let id = u32::from_le_bytes(
            bytes
                .try_into()
                .map_err(|_| StoreError::Format("Invalid pending note archive.".into()))?,
        );
        let (mut note, files) = self.read(id)?;
        if note.front.status != Status::Closed {
            note.front.status = Status::Closed;
            replace_private(&files.note, note.render().as_bytes())?;
        }
        let destination = self.archive_dir().join(format!("{id:04}"));
        if files.dir != destination {
            fs::rename(files.dir, destination)?;
        }
        Ok(fs::remove_file(marker)?)
    }

    fn archive_dir(&self) -> PathBuf {
        self.storage.join("archive")
    }

    fn lock(&self) -> Result<File, StoreError> {
        // The directory keeps the same inode when state.json is replaced.
        let dir = File::open(&self.storage)?;
        dir.lock()?;
        self.finish_pending_close()?;
        Ok(dir)
    }

    fn read_lock(&self) -> io::Result<File> {
        let dir = File::open(&self.storage)?;
        dir.lock_shared()?;
        Ok(dir)
    }

    fn state_path(&self) -> PathBuf {
        self.storage.join("state.json")
    }

    fn write_state(&self, next_id: u64) -> io::Result<()> {
        let data = serde_json::to_vec(&State { next_id }).expect("state is serializable");
        replace_private(&self.state_path(), &data)
    }

    fn next_available_id(&self) -> io::Result<u64> {
        let mut largest = 0;
        for dir in [self.notes_dir(), self.archive_dir()] {
            for entry in fs::read_dir(dir)? {
                if let Some(id) = directory_id(&entry?, true)? {
                    largest = largest.max(id);
                }
            }
        }
        Ok(u64::from(largest) + 1)
    }
}

fn directory_id(entry: &fs::DirEntry, include_pending: bool) -> io::Result<Option<u32>> {
    let name = entry.file_name();
    let Some(mut name) = name.to_str() else {
        return Ok(None);
    };
    if include_pending {
        name = name.strip_prefix(".pending-").unwrap_or(name);
    }
    let Ok(id) = name.parse::<u32>() else {
        return Ok(None);
    };
    Ok((name == format!("{id:04}") && entry.file_type()?.is_dir()).then_some(id))
}

fn read_note(dir: PathBuf, id: u32) -> Result<Option<(Note, NoteFiles)>, StoreError> {
    let path = dir.join("note.md");
    let markdown = match fs::read_to_string(&path) {
        Ok(markdown) => markdown,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let note = Note::parse(&markdown)
        .map_err(|error| StoreError::Format(format!("{}: {error}", path.display())))?;
    if note.front.id != id {
        return Err(StoreError::Format(format!(
            "{}: expected note ID {id}, found {}",
            path.display(),
            note.front.id
        )));
    }
    let after = dir.join("after.png");
    let files = NoteFiles {
        note: path,
        crop: dir.join("crop.png"),
        context: dir.join("context.png"),
        viewport: dir.join("viewport.png"),
        after: after.is_file().then_some(after),
        dir,
    };
    Ok(Some((note, files)))
}

fn ensure_private_dir(path: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && path.symlink_metadata()?.is_dir() =>
        {
            Ok(())
        }
        result => result,
    }
}

fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?
        .write_all(data)
}

fn replace_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    // A prior interrupted write may have left the temporary file behind.
    match fs::remove_file(&temp) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    write_private(&temp, data)?;
    fs::rename(temp, path)
}
