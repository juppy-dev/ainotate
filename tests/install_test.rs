use ainotate::install::*;
use std::{cell::RefCell, collections::BTreeSet, fs, io, os::unix::fs::symlink, path::Path};

#[test]
fn upsert_is_idempotent() {
    for x in ["", "# Mine\n", "# Mine"] {
        let once = upsert_block(x).unwrap();
        assert_eq!(upsert_block(&once).unwrap(), once);
    }
}
#[test]
fn remove_restores_original() {
    for x in ["", "# Mine\n", "# Mine"] {
        assert_eq!(remove_block(&upsert_block(x).unwrap()).unwrap(), x);
    }
}
#[test]
fn upsert_replaces_stale_block_only() {
    let old = format!("top\n\n{MARKER_START}\nold body\n{MARKER_END}\nbottom\n");
    let new = upsert_block(&old).unwrap();
    assert!(
        new.starts_with("top\n\n")
            && new.ends_with("bottom\n")
            && !new.contains("old body")
            && new.contains(GLOBAL_BLOCK)
    );
}
#[test]
fn mismatched_markers_refused() {
    for bad in [
        format!("{MARKER_START}\nx\n"),
        format!("{MARKER_START}\n{MARKER_START}\n{MARKER_END}\n"),
        format!("{MARKER_END}\n{MARKER_START}\n"),
    ] {
        assert!(matches!(
            upsert_block(&bad),
            Err(InstallError::MismatchedMarkers { .. })
        ));
    }
}
#[derive(Default)]
struct Runner {
    registered: RefCell<BTreeSet<String>>,
    commands: RefCell<Vec<(String, Vec<String>)>>,
    missing_codex: bool,
}

impl CommandRunner for Runner {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<bool> {
        if program == "codex" && self.missing_codex {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        self.commands
            .borrow_mut()
            .push((program.into(), args.iter().map(|s| s.to_string()).collect()));
        match args[1] {
            "get" => Ok(self.registered.borrow().contains(program)),
            "add" => Ok(self.registered.borrow_mut().insert(program.into())),
            "remove" => Ok(self.registered.borrow_mut().remove(program)),
            other => panic!("unexpected command {other}"),
        }
    }
}

#[derive(Default)]
struct Login(RefCell<bool>);
impl LoginItem for Login {
    fn register(&self) -> anyhow::Result<()> {
        *self.0.borrow_mut() = true;
        Ok(())
    }
    fn unregister(&self) -> anyhow::Result<()> {
        *self.0.borrow_mut() = false;
        Ok(())
    }
}

fn paths(root: &Path) -> InstallPaths {
    let exe = root.join("ainotate.app/Contents/MacOS/ainotate");
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(&exe, "executable").unwrap();
    InstallPaths {
        claude_md: root.join("claude/CLAUDE.md"),
        codex_agents_md: root.join("codex/AGENTS.md"),
        bin_link: root.join("bin/ainotate"),
        exe,
    }
}

fn write_file(path: &Path, content: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn install_twice_registers_once() {
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(temp.path());
    let runner = Runner::default();
    let login = Login::default();
    install(&paths, &runner, &login).unwrap();
    let first = fs::read(&paths.claude_md).unwrap();
    let second = fs::read(&paths.codex_agents_md).unwrap();
    install(&paths, &runner, &login).unwrap();
    assert_eq!(fs::read(&paths.claude_md).unwrap(), first);
    assert_eq!(fs::read(&paths.codex_agents_md).unwrap(), second);
    for cli in ["claude", "codex"] {
        assert_eq!(
            runner
                .commands
                .borrow()
                .iter()
                .filter(|(cmd, args)| cmd == cli && args[1] == "add")
                .count(),
            1
        );
    }
    assert!(*login.0.borrow());
}

#[test]
fn install_skips_missing_cli() {
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(temp.path());
    let runner = Runner {
        missing_codex: true,
        ..Runner::default()
    };
    let report = install(&paths, &runner, &Login::default()).unwrap();
    assert!(report.iter().any(|line| line == "codex not found; skipped"));
    assert!(runner.registered.borrow().contains("claude"));
}

#[test]
fn symlink_rules() {
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(temp.path());
    let runner = Runner::default();
    let login = Login::default();
    fs::create_dir_all(paths.bin_link.parent().unwrap()).unwrap();
    symlink("old-target", &paths.bin_link).unwrap();
    install(&paths, &runner, &login).unwrap();
    assert_eq!(fs::read_link(&paths.bin_link).unwrap(), paths.exe);
    install(&paths, &runner, &login).unwrap();
    assert_eq!(fs::read_link(&paths.bin_link).unwrap(), paths.exe);
    fs::remove_file(&paths.bin_link).unwrap();
    fs::write(&paths.bin_link, "existing executable").unwrap();
    assert!(install(&paths, &runner, &login).is_err());
    assert_eq!(
        fs::read_to_string(&paths.bin_link).unwrap(),
        "existing executable"
    );
}

#[test]
fn install_aborts_on_mismatched_markers_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(temp.path());
    let runner = Runner::default();
    write_file(&paths.claude_md, b"Good file\n");
    write_file(&paths.codex_agents_md, MARKER_END.as_bytes());
    assert!(install(&paths, &runner, &Login::default()).is_err());
    assert_eq!(fs::read(&paths.claude_md).unwrap(), b"Good file\n");
    assert_eq!(
        fs::read_to_string(&paths.codex_agents_md).unwrap(),
        MARKER_END
    );
    assert!(fs::symlink_metadata(&paths.bin_link).is_err());
    assert!(runner.commands.borrow().is_empty());
}

#[test]
fn uninstall_restores_files_and_removes_registration() {
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(temp.path());
    let runner = Runner::default();
    let login = Login::default();
    write_file(&paths.claude_md, b"# Original\n\n");
    write_file(&paths.codex_agents_md, b"Other instructions");
    install(&paths, &runner, &login).unwrap();
    uninstall(&paths, &runner, &login).unwrap();
    assert_eq!(fs::read(&paths.claude_md).unwrap(), b"# Original\n\n");
    assert_eq!(
        fs::read(&paths.codex_agents_md).unwrap(),
        b"Other instructions"
    );
    assert!(fs::symlink_metadata(&paths.bin_link).is_err());
    assert!(runner.registered.borrow().is_empty());
    assert!(!*login.0.borrow());
}

#[test]
fn install_preserves_edits_made_during_mcp_registration() {
    struct Editor<'a>(&'a Path, Runner);
    impl CommandRunner for Editor<'_> {
        fn run(&self, program: &str, args: &[&str]) -> io::Result<bool> {
            if program == "claude" && args[1] == "get" {
                fs::write(self.0, "Updated while installing\n")?;
            }
            self.1.run(program, args)
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(temp.path());
    write_file(&paths.claude_md, b"Original\n");
    let editor = Editor(&paths.claude_md, Runner::default());
    assert!(install(&paths, &editor, &Login::default()).is_err());
    assert_eq!(
        fs::read(&paths.claude_md).unwrap(),
        b"Updated while installing\n"
    );
    install(&paths, &editor.1, &Login::default()).unwrap();
    assert!(
        fs::read_to_string(&paths.claude_md)
            .unwrap()
            .starts_with("Updated while installing\n")
    );
}

#[test]
fn uninstall_preserves_a_replacement_executable() {
    struct Replacer<'a>(&'a Path, Runner);
    impl CommandRunner for Replacer<'_> {
        fn run(&self, program: &str, args: &[&str]) -> io::Result<bool> {
            if program == "codex" && args[1] == "remove" {
                fs::remove_file(self.0)?;
                fs::write(self.0, "replacement")?;
            }
            self.1.run(program, args)
        }
    }
    let temp = tempfile::tempdir().unwrap();
    let paths = paths(temp.path());
    let runner = Runner::default();
    install(&paths, &runner, &Login::default()).unwrap();
    uninstall(
        &paths,
        &Replacer(&paths.bin_link, runner),
        &Login::default(),
    )
    .unwrap();
    assert_eq!(fs::read(&paths.bin_link).unwrap(), b"replacement");
}
