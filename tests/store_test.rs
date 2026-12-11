use ainotate::{
    geom::Rect,
    imaging::{PreparedImages, encode_png},
    store::{
        NewNote, NoteMeta, NoteStore, StoreError,
        note::{Kind, Status},
        project::{ensure_git_exclude, project_root},
    },
};
use image::RgbaImage;
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command, sync::Barrier, thread};

fn fake_new_note(text: &str) -> NewNote {
    let png = encode_png(&RgbaImage::new(1, 1));
    NewNote {
        kind: Kind::Annotate,
        text: text.into(),
        meta: NoteMeta {
            url: None,
            app: None,
            viewport: None,
            color_scheme: None,
            reduced_motion: None,
            crop: Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            target: None,
            source: None,
        },
        images: PreparedImages {
            crop_png: png.clone(),
            context_png: png.clone(),
            viewport_png: png,
        },
    }
}

fn git_init(path: &Path) {
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .current_dir(path)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn stale_state_skips_partial_and_archived_ids() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    let storage = store.root().join(".ainotate");
    store.create(fake_new_note("Closed")).unwrap();
    let (mut note, files) = store.get(1).unwrap();
    note.front.status = Status::Closed;
    fs::write(files.note, note.render()).unwrap();
    fs::rename(files.dir, storage.join("archive/0001")).unwrap();
    fs::create_dir(store.notes_dir().join("0004")).unwrap();
    fs::create_dir(store.notes_dir().join(".pending-0006")).unwrap();
    fs::write(storage.join("state.json"), r#"{"next_id":1}"#).unwrap();
    drop(store);

    let reopened = NoteStore::open(dir.path()).unwrap();
    assert_eq!(reopened.create(fake_new_note("New")).unwrap(), 7);
    assert_eq!(reopened.list(&[Status::Closed]).unwrap()[0].id, 1);
    assert_eq!(reopened.list(&[Status::Open]).unwrap()[0].id, 7);
    assert_eq!(reopened.get(1).unwrap().0.front.status, Status::Closed);
}

#[test]
fn simultaneous_writes_use_distinct_ids_and_one_resolution() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    store.create(fake_new_note("Resolve me")).unwrap();
    let barrier = Barrier::new(8);
    let results = thread::scope(|scope| {
        (0..8)
            .map(|index| {
                let dir = &dir;
                let barrier = &barrier;
                scope.spawn(move || {
                    let store = NoteStore::open(dir.path()).unwrap();
                    barrier.wait();
                    let id = store.create(fake_new_note("Concurrent")).unwrap();
                    (id, store.resolve(1, &format!("Summary {index}")))
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    let mut ids = Vec::new();
    let mut resolved = 0;
    for (id, result) in results {
        ids.push(id);
        match result {
            Ok(Status::Resolved) => resolved += 1,
            Err(StoreError::InvalidTransition {
                id: 1,
                from: Status::Resolved,
            }) => {}
            result => panic!("unexpected resolution: {result:?}"),
        }
    }
    ids.sort_unstable();
    assert_eq!(ids, (2..=9).collect::<Vec<_>>());
    assert_eq!(resolved, 1);
}

#[test]
fn notes_and_state_remain_private_and_replace_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    let storage = store.root().join(".ainotate");
    let state_before = dir.path().join("state-before.json");
    fs::hard_link(storage.join("state.json"), &state_before).unwrap();
    let id = store.create(fake_new_note("Private")).unwrap();
    assert_eq!(
        fs::read_to_string(state_before).unwrap(),
        r#"{"next_id":1}"#
    );

    let (_, files) = store.get(id).unwrap();
    let note_before = dir.path().join("note-before.md");
    fs::hard_link(&files.note, &note_before).unwrap();
    store.resolve(id, "Done").unwrap();
    assert!(
        fs::read_to_string(note_before)
            .unwrap()
            .contains("status: open")
    );
    for path in [storage, store.notes_dir(), files.dir] {
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }
    for path in [files.note, files.crop, files.context, files.viewport] {
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }
}

#[test]
fn create_allocates_sequential_ids_and_writes_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    assert_eq!(store.create(fake_new_note("a")).unwrap(), 1);
    assert_eq!(store.create(fake_new_note("b")).unwrap(), 2);
    for name in ["note.md", "crop.png", "context.png", "viewport.png"] {
        assert!(
            dir.path().join(".ainotate/notes/0002").join(name).is_file(),
            "{name}"
        );
    }
    assert_eq!(
        fs::read_to_string(dir.path().join(".ainotate/state.json"))
            .unwrap()
            .trim(),
        r#"{"next_id":3}"#
    );
}

#[test]
fn ids_continue_after_reopening_store() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        NoteStore::open(dir.path())
            .unwrap()
            .create(fake_new_note("first"))
            .unwrap(),
        1
    );
    assert_eq!(
        NoteStore::open(dir.path())
            .unwrap()
            .create(fake_new_note("second"))
            .unwrap(),
        2
    );
}

#[test]
fn list_filters_by_status_sorted() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    for text in ["First line\nmore", "Second", "Third"] {
        store.create(fake_new_note(text)).unwrap();
    }
    store.resolve(2, "Raised contrast.").unwrap();
    let open = store.list(&[Status::Open]).unwrap();
    assert_eq!(open.iter().map(|n| n.id).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(open[0].first_line, "First line");
    assert_eq!(store.list(&[Status::Resolved]).unwrap()[0].id, 2);
}

#[test]
fn resolve_transitions() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    let id = store.create(fake_new_note("Fix contrast.")).unwrap();
    assert_eq!(store.resolve(id, "Changed ink.").unwrap(), Status::Resolved);
    let (mut note, files) = store.get(id).unwrap();
    assert_eq!(note.agent.as_deref(), Some("Changed ink."));
    assert!(matches!(
        store.resolve(id, "Again"),
        Err(StoreError::InvalidTransition {
            from: Status::Resolved,
            ..
        })
    ));
    note.front.status = Status::Reopened;
    fs::write(files.note, note.render()).unwrap();
    assert_eq!(
        store.resolve(id, "Adjusted hover ink.").unwrap(),
        Status::Resolved
    );
}

#[test]
fn get_unknown_id_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    assert!(matches!(store.get(99), Err(StoreError::NotFound(99))));
}

#[test]
fn reviewer_edits_reopens_and_archives_the_original_capture() {
    let project = tempfile::tempdir().unwrap();
    let store = NoteStore::open(project.path()).unwrap();
    let id = store.create(fake_new_note("Move the label.")).unwrap();
    let (_, files) = store.get(id).unwrap();
    let crop = fs::read(&files.crop).unwrap();
    store
        .edit_text(id, "Move the label.", "Move it above the field.")
        .unwrap();
    assert!(
        store
            .edit_text(id, "Move the label.", "Outdated edit")
            .is_err()
    );
    assert!(store.close(id).is_err());
    store.resolve(id, "Moved it up.").unwrap();
    assert!(
        store
            .edit_text(id, "Move it above the field.", "Late edit")
            .is_err()
    );
    assert!(store.reopen(id, "   ").is_err());
    store.reopen(id, "Still overlaps on focus.").unwrap();
    let reopened = store.get(id).unwrap().0;
    assert_eq!(reopened.text, "Move it above the field.");
    assert_eq!(reopened.agent.as_deref(), Some("Moved it up."));
    assert_eq!(reopened.follow_ups[0].text, "Still overlaps on focus.");
    assert_eq!(
        store.list(&[Status::Open, Status::Reopened]).unwrap()[0].id,
        id
    );
    store
        .resolve(id, "Added room for the focused label.")
        .unwrap();
    store.close(id).unwrap();
    assert!(!files.dir.exists());
    let reopened_store = NoteStore::open(project.path()).unwrap();
    let (closed, archived) = reopened_store.get(id).unwrap();
    assert_eq!(closed.front.status, Status::Closed);
    assert_eq!(archived.dir, store.root().join(".ainotate/archive/0001"));
    assert_eq!(fs::read(archived.crop).unwrap(), crop);
    assert_eq!(reopened_store.list(&[Status::Closed]).unwrap().len(), 1);
    assert!(reopened_store.list(&[Status::Resolved]).unwrap().is_empty());
    assert!(reopened_store.reopen(id, "Stale window").is_err());
}

#[test]
fn interrupted_archive_finishes_at_each_commit_point() {
    for phase in 0..3 {
        let project = tempfile::tempdir().unwrap();
        let store = NoteStore::open(project.path()).unwrap();
        let id = store
            .create(fake_new_note("Checking the archive."))
            .unwrap();
        store.resolve(id, "Fixed.").unwrap();
        let (mut note, files) = store.get(id).unwrap();
        fs::write(store.root().join(".ainotate/.closing"), id.to_le_bytes()).unwrap();
        if phase >= 1 {
            note.front.status = Status::Closed;
            fs::write(&files.note, note.render()).unwrap();
        }
        if phase == 2 {
            fs::rename(&files.dir, store.root().join(".ainotate/archive/0001")).unwrap();
        }
        let recovered = NoteStore::open(project.path()).unwrap();
        let (note, files) = recovered.get(id).unwrap();
        assert_eq!(note.front.status, Status::Closed);
        assert!(files.crop.is_file());
        assert_eq!(files.dir, store.root().join(".ainotate/archive/0001"));
        assert!(!store.root().join(".ainotate/.closing").exists());
    }
}

#[test]
fn project_root_of_subdir_is_repo_root() {
    let dir = tempfile::tempdir().unwrap();
    git_init(dir.path());
    let sub = dir.path().join("apps/web");
    fs::create_dir_all(&sub).unwrap();
    assert_eq!(project_root(&sub), dir.path().canonicalize().unwrap());
    let plain = tempfile::tempdir().unwrap();
    assert_eq!(
        project_root(plain.path()),
        plain.path().canonicalize().unwrap()
    );
}

#[test]
fn opening_missing_paths_uses_the_same_root_each_time() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let repo = base.join("repo");
    fs::create_dir(&repo).unwrap();
    git_init(&repo);
    let nested = repo.join("missing/subdir");
    for _ in 0..2 {
        assert_eq!(NoteStore::open(&nested).unwrap().root(), repo);
    }
    assert!(!nested.exists());

    let inbox = base.join(".ainotate/inbox");
    for _ in 0..2 {
        assert_eq!(NoteStore::open(&inbox).unwrap().root(), inbox);
    }
    assert!(inbox.join(".ainotate/state.json").is_file());
}

#[test]
fn git_exclude_added_once() {
    let dir = tempfile::tempdir().unwrap();
    git_init(dir.path());
    let file = dir.path().join(".git/info/exclude");
    fs::write(&file, "existing-pattern").unwrap();
    ensure_git_exclude(dir.path()).unwrap();
    ensure_git_exclude(dir.path()).unwrap();
    assert_eq!(
        fs::read_to_string(file)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["existing-pattern", ".ainotate/"]
    );
    assert!(!ensure_git_exclude(tempfile::tempdir().unwrap().path()).unwrap());
}

#[test]
fn linked_worktree_has_its_own_store_and_uses_common_git_exclude() {
    let temp = tempfile::tempdir().unwrap();
    let repo = temp.path().join("repo");
    fs::create_dir(&repo).unwrap();
    git_init(&repo);
    assert!(
        Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-qm",
                "Initial commit",
            ])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success()
    );
    let worktree = temp.path().join("linked worktree");
    assert!(
        Command::new("git")
            .args(["worktree", "add", "--detach", "-q"])
            .arg(&worktree)
            .current_dir(&repo)
            .status()
            .unwrap()
            .success()
    );
    let subdir = worktree.join("app/web");
    fs::create_dir_all(&subdir).unwrap();
    let store = NoteStore::open(&subdir).unwrap();
    assert_eq!(store.root(), worktree.canonicalize().unwrap());
    assert!(!subdir.join(".ainotate").exists());
    assert!(!repo.join(".ainotate").exists());
    let exclude = fs::read_to_string(repo.join(".git/info/exclude")).unwrap();
    assert_eq!(
        exclude.lines().filter(|line| *line == ".ainotate/").count(),
        1
    );
}

#[test]
fn delete_hands_open_notes_to_trash_and_keeps_ids_unused() {
    let dir = tempfile::tempdir().unwrap();
    let trash = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    for text in ["one", "two", "three"] {
        store.create(fake_new_note(text)).unwrap();
    }
    store.resolve(2, "Fixed").unwrap();
    store.reopen(2, "Still broken").unwrap();
    store.resolve(3, "Fixed").unwrap();
    let to_trash = |path: &Path| fs::rename(path, trash.path().join(path.file_name().unwrap()));

    store.delete(1, to_trash).unwrap();
    store.delete(2, to_trash).unwrap();
    assert!(trash.path().join("0001/crop.png").is_file());
    assert!(trash.path().join("0002/note.md").is_file());
    assert!(matches!(store.get(1), Err(StoreError::NotFound(1))));
    assert!(matches!(
        store.delete(3, to_trash),
        Err(StoreError::InvalidTransition {
            id: 3,
            from: Status::Resolved
        })
    ));
    assert!(matches!(
        store.delete(9, to_trash),
        Err(StoreError::NotFound(9))
    ));
    assert_eq!(store.create(fake_new_note("four")).unwrap(), 4);
}

#[test]
fn after_images_replace_skip_reasons_and_stale_images() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    store.create(fake_new_note("one")).unwrap();
    assert!(matches!(
        store.record_after(1, Ok(&[1, 2, 3])),
        Err(StoreError::InvalidTransition {
            id: 1,
            from: Status::Open
        })
    ));
    store.resolve(1, "Fixed").unwrap();

    store.record_after(1, Ok(&[1, 2, 3])).unwrap();
    let (note, files) = store.get(1).unwrap();
    assert_eq!(fs::read(files.after.unwrap()).unwrap(), [1, 2, 3]);
    assert_eq!(note.front.after_skipped, None);

    store.record_after(1, Err("The element is gone.")).unwrap();
    let (note, files) = store.get(1).unwrap();
    assert_eq!(files.after, None);
    assert_eq!(
        note.front.after_skipped.as_deref(),
        Some("The element is gone.")
    );

    store.record_after(1, Ok(&[4])).unwrap();
    let (note, files) = store.get(1).unwrap();
    assert_eq!(fs::read(files.after.unwrap()).unwrap(), [4]);
    assert_eq!(note.front.after_skipped, None);
}

#[test]
fn recrop_replaces_open_note_images_and_crop() {
    let dir = tempfile::tempdir().unwrap();
    let store = NoteStore::open(dir.path()).unwrap();
    store.create(fake_new_note("one")).unwrap();
    let crop = Rect {
        x: 1.,
        y: 2.,
        width: 3.,
        height: 4.,
    };
    store.recrop(1, crop, &[1], &[2]).unwrap();
    let (note, files) = store.get(1).unwrap();
    assert_eq!(note.front.crop, crop);
    assert_eq!(note.text, "one");
    assert_eq!(fs::read(files.crop).unwrap(), [1]);
    assert_eq!(fs::read(files.context).unwrap(), [2]);
    store.resolve(1, "Fixed").unwrap();
    assert!(matches!(
        store.recrop(1, crop, &[1], &[2]),
        Err(StoreError::InvalidTransition {
            id: 1,
            from: Status::Resolved
        })
    ));
}
