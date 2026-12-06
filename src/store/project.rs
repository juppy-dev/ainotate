use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) fn canonical_path(dir: &Path) -> PathBuf {
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
    let Some((ancestor, mut canonical)) = dir
        .ancestors()
        .find_map(|path| path.canonicalize().ok().map(|canonical| (path, canonical)))
    else {
        return dir;
    };
    canonical.extend(
        dir.strip_prefix(ancestor)
            .expect("path starts with its ancestor"),
    );
    canonical
}

pub fn project_root(dir: &Path) -> PathBuf {
    let dir = canonical_path(dir);
    dir.ancestors()
        .find(|path| path.is_dir())
        .and_then(|parent| git_path(parent, &["--show-toplevel"]).ok().flatten())
        .and_then(|root| root.canonicalize().ok())
        .unwrap_or(dir)
}

pub fn ensure_git_exclude(root: &Path) -> io::Result<bool> {
    let Some(path) = git_path(root, &["--git-path", "info/exclude"])? else {
        return Ok(false);
    };
    let path = root.join(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    file.lock()?;
    let mut existing = Vec::new();
    file.read_to_end(&mut existing)?;
    if existing
        .split(|byte| *byte == b'\n')
        .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == b".ainotate/")
    {
        return Ok(true);
    }
    let rule: &[u8] = if existing.is_empty() || existing.ends_with(b"\n") {
        b".ainotate/\n"
    } else {
        b"\n.ainotate/\n"
    };
    file.write_all(rule)?;
    Ok(true)
}

fn git_path(dir: &Path, args: &[&str]) -> io::Result<Option<PathBuf>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .arg("rev-parse")
        .args(args)
        .output();
    let mut output = match output {
        Ok(output) if output.status.success() => output.stdout,
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if output.last() == Some(&b'\n') {
        output.pop();
    }
    Ok(Some(PathBuf::from(OsString::from_vec(output))))
}
