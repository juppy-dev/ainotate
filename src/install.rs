use std::{
    fs::{self, File},
    io::{self, Write},
    ops::Range,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

use objc2_service_management::{SMAppService, SMAppServiceStatus};
use tempfile::{NamedTempFile, tempdir_in};
use thiserror::Error;

pub const MARKER_START: &str = "<!-- ainotate:start -->";
pub const MARKER_END: &str = "<!-- ainotate:end -->";
pub const GLOBAL_BLOCK: &str = r#"## ainotate — visual review notes
- After you finish frontend changes the user can see in a browser, offer once per finished task, in one line: "Open a review of <url>?" On yes, call the ainotate MCP tool `start_review` with the dev-server URL and this project's directory.
- Then wait. The user captures notes and tells you when they're done.
- On "done": go through `list_notes` in order with `get_note`, fix, then `resolve_note` saying what changed. Skip notes you can't act on confidently and ask about them together at the end."#;

#[derive(Debug, Error)]
pub enum InstallError {
    #[error(
        "Mismatched ainotate markers in {location}. Keep one complete pair or remove both markers."
    )]
    MismatchedMarkers { location: String },
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Setup(#[from] anyhow::Error),
}

fn marker_range(existing: &str) -> Result<Option<Range<usize>>, InstallError> {
    let invalid = || InstallError::MismatchedMarkers {
        location: "the instruction file".into(),
    };
    let mut start = None;
    let mut block = None;
    let mut offset = 0;
    for line in existing.split_inclusive('\n') {
        let end = offset + line.len();
        match line.trim_end_matches(['\r', '\n']) {
            MARKER_START if start.is_none() && block.is_none() => start = Some(offset),
            MARKER_END if start.is_some() && block.is_none() => {
                block = Some(start.take().unwrap()..end)
            }
            other if other.trim_start().starts_with("<!--") && other.contains("ainotate:") => {
                return Err(invalid());
            }
            _ => {}
        }
        offset = end;
    }
    if start.is_some() {
        return Err(invalid());
    }
    Ok(block)
}

pub fn upsert_block(existing: &str) -> Result<String, InstallError> {
    let block = format!("{MARKER_START}\n{GLOBAL_BLOCK}\n{MARKER_END}\n");
    if let Some(range) = marker_range(existing)? {
        let mut text = existing.to_owned();
        text.replace_range(range, &block);
        return Ok(text);
    }
    // Use a CRLF blank separator when we also supply the preceding line's missing terminator.
    // This preserves that distinction on uninstall without altering the managed block.
    let separator = if existing.is_empty() {
        ""
    } else if existing.ends_with('\n') {
        "\n"
    } else {
        "\n\r\n"
    };
    Ok(format!("{existing}{separator}{block}"))
}

pub fn remove_block(existing: &str) -> Result<String, InstallError> {
    let Some(range) = marker_range(existing)? else {
        return Ok(existing.into());
    };
    let prefix = &existing[..range.start];
    let prefix = if range.end == existing.len() {
        prefix
            .strip_suffix("\n\r\n")
            .or_else(|| {
                prefix
                    .ends_with("\n\n")
                    .then(|| &prefix[..prefix.len() - 1])
            })
            .unwrap_or(prefix)
    } else {
        prefix
    };
    Ok(format!("{prefix}{}", &existing[range.end..]))
}

pub trait CommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<bool>;
}

pub struct ProcessRunner;
impl CommandRunner for ProcessRunner {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<bool> {
        Ok(Command::new(program).args(args).output()?.status.success())
    }
}

pub trait LoginItem {
    fn register(&self) -> anyhow::Result<()>;
    fn unregister(&self) -> anyhow::Result<()>;
}

pub struct SmAppServiceLoginItem;
impl LoginItem for SmAppServiceLoginItem {
    fn register(&self) -> anyhow::Result<()> {
        unsafe {
            let service = SMAppService::mainAppService();
            if !matches!(
                service.status(),
                SMAppServiceStatus::Enabled | SMAppServiceStatus::RequiresApproval
            ) {
                service.registerAndReturnError().map_err(|error| {
                    anyhow::anyhow!("Register ainotate as a login item: {error}")
                })?;
            }
        }
        Ok(())
    }
    fn unregister(&self) -> anyhow::Result<()> {
        unsafe {
            let service = SMAppService::mainAppService();
            if matches!(
                service.status(),
                SMAppServiceStatus::Enabled | SMAppServiceStatus::RequiresApproval
            ) {
                service
                    .unregisterAndReturnError()
                    .map_err(|error| anyhow::anyhow!("Remove ainotate login item: {error}"))?;
            }
        }
        Ok(())
    }
}

pub struct InstallPaths {
    pub claude_md: PathBuf,
    pub codex_agents_md: PathBuf,
    pub bin_link: PathBuf,
    pub exe: PathBuf,
}
impl InstallPaths {
    pub fn default_for_user() -> io::Result<Self> {
        let home = dirs::home_dir()
            .ok_or_else(|| io::Error::other("Could not find the user's home directory."))?;
        Ok(Self {
            claude_md: home.join(".claude/CLAUDE.md"),
            codex_agents_md: home.join(".codex/AGENTS.md"),
            bin_link: home.join(".local/bin/ainotate"),
            exe: std::env::current_exe()?.canonicalize()?,
        })
    }
}

struct InstructionFile {
    path: PathBuf,
    before: String,
    after: String,
}

impl InstructionFile {
    fn read(path: &Path) -> io::Result<String> {
        match fs::read_to_string(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            result => result,
        }
    }

    fn prepare(path: &Path, enabled: bool) -> Result<Self, InstallError> {
        // Follow a user's symlink before atomic replacement, including a dangling link to a new file.
        let path = match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_symlink() => {
                let target = path.parent().unwrap().join(fs::read_link(path)?);
                if target.exists() {
                    target.canonicalize()?
                } else {
                    target
                }
            }
            _ => path.to_owned(),
        };
        let before = Self::read(&path)?;
        let edit = if enabled { upsert_block } else { remove_block };
        let after = edit(&before).map_err(|_| InstallError::MismatchedMarkers {
            location: path.display().to_string(),
        })?;
        Ok(Self {
            path,
            before,
            after,
        })
    }

    fn write(&self) -> io::Result<()> {
        if self.before == self.after {
            return Ok(());
        }
        let parent = self.path.parent().unwrap();
        fs::create_dir_all(parent)?;
        let mut temp = NamedTempFile::new_in(parent)?;
        if let Ok(metadata) = self.path.metadata() {
            temp.as_file().set_permissions(metadata.permissions())?;
        }
        temp.write_all(self.after.as_bytes())?;
        temp.as_file().sync_all()?;
        // The agent CLIs can take seconds. Preserve edits made while setup was running.
        if Self::read(&self.path)? != self.before {
            return Err(io::Error::other(format!(
                "{} changed during setup. Run the command again to apply the change to the latest file.",
                self.path.display()
            )));
        }
        temp.persist(&self.path)?;
        Ok(())
    }
}

fn agent_setup(
    runner: &dyn CommandRunner,
    program: &str,
    bin: &str,
    enabled: bool,
) -> Result<String, InstallError> {
    let present = match runner.run(program, &["mcp", "get", "ainotate"]) {
        Ok(present) => present,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(format!("{program} not found; skipped"));
        }
        Err(error) => return Err(error.into()),
    };
    if present != enabled {
        let args: &[&str] = match (program, enabled) {
            ("claude", true) => &["mcp", "add", "-s", "user", "ainotate", "--", bin, "mcp"],
            ("claude", false) => &["mcp", "remove", "-s", "user", "ainotate"],
            (_, true) => &["mcp", "add", "ainotate", "--", bin, "mcp"],
            (_, false) => &["mcp", "remove", "ainotate"],
        };
        if !runner.run(program, args)? {
            return Err(anyhow::anyhow!("{program} mcp {} failed for ainotate.", args[1]).into());
        }
    }
    let status = if enabled { "configured" } else { "removed" };
    Ok(format!("{program} MCP {status}"))
}

fn links_to_executable(paths: &InstallPaths) -> io::Result<bool> {
    let target = match fs::read_link(&paths.bin_link) {
        Ok(target) => paths.bin_link.parent().unwrap().join(target),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
            ) =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    Ok(target == paths.exe || target.canonicalize().is_ok_and(|p| p == paths.exe))
}

fn configure(
    paths: &InstallPaths,
    runner: &dyn CommandRunner,
    login: &dyn LoginItem,
    enabled: bool,
) -> Result<Vec<String>, InstallError> {
    let lock = File::open(&paths.exe)?;
    lock.lock()?;
    let files = [
        InstructionFile::prepare(&paths.claude_md, enabled)?,
        InstructionFile::prepare(&paths.codex_agents_md, enabled)?,
    ];
    let bin = paths
        .bin_link
        .to_str()
        .ok_or_else(|| io::Error::other("The CLI link must have a UTF-8 path."))?;
    let parent = paths.bin_link.parent().unwrap();
    let own_link = match fs::symlink_metadata(&paths.bin_link) {
        Ok(meta) if meta.is_symlink() => links_to_executable(paths)?,
        Ok(_) if enabled => {
            return Err(anyhow::anyhow!(
                "A file already exists at {bin}. Move it before installing ainotate."
            )
            .into());
        }
        Ok(_) => false,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    if enabled && !own_link {
        fs::create_dir_all(parent)?;
        let staging = tempdir_in(parent)?;
        let link = staging.path().join("ainotate");
        symlink(&paths.exe, &link)?;
        fs::rename(link, &paths.bin_link)?;
    }
    let mut report = Vec::new();
    for program in ["claude", "codex"] {
        report.push(agent_setup(runner, program, bin, enabled)?);
    }
    if enabled {
        login.register()?;
    } else {
        login.unregister()?;
    }
    for file in files {
        file.write()?;
    }
    if !enabled && own_link && links_to_executable(paths)? {
        fs::remove_file(&paths.bin_link)?;
    }
    report.push(if enabled {
        format!("Installed {bin}")
    } else {
        "Uninstalled ainotate integrations".into()
    });
    Ok(report)
}

pub fn install(
    paths: &InstallPaths,
    runner: &dyn CommandRunner,
    login: &dyn LoginItem,
) -> Result<Vec<String>, InstallError> {
    configure(paths, runner, login, true)
}

pub fn uninstall(
    paths: &InstallPaths,
    runner: &dyn CommandRunner,
    login: &dyn LoginItem,
) -> Result<Vec<String>, InstallError> {
    configure(paths, runner, login, false)
}
