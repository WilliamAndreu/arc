//! Read-only Git inspection for local workspace repositories.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_GIT_OUTPUT: u64 = 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct RepositoryStatus {
    pub root: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub dirty: bool,
}

/// Resolve the repository root and inspect its working tree without updating the index.
pub fn inspect(directory: &Path) -> io::Result<RepositoryStatus> {
    let root = git(directory, &["rev-parse", "--show-toplevel"])?;
    let root = PathBuf::from(root.trim_end_matches(['\r', '\n']));
    if !root.is_absolute() {
        return Err(io::Error::other(
            "Git did not return an absolute repository root",
        ));
    }
    let status = git(&root, &["status", "--porcelain=v2", "--branch", "-z"])?;
    Ok(parse_status(root, &status))
}

fn git(directory: &Path, arguments: &[&str]) -> io::Result<String> {
    let mut command = Command::new(crate::executable::resolve("git", directory)?);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        command.env_remove(key);
    }
    let mut process = command
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-C"])
        .arg(directory)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = process.stdout.take().expect("Git stdout was piped");
    let mut bytes = Vec::new();
    let read = stdout.take(MAX_GIT_OUTPUT + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > MAX_GIT_OUTPUT {
        let _ = process.kill();
    }
    let exit = process.wait()?;
    read?;
    if bytes.len() as u64 > MAX_GIT_OUTPUT {
        return Err(io::Error::other(
            "Git status exceeds the workspace output limit",
        ));
    }
    if !exit.success() {
        return Err(io::Error::other(format!(
            "Git {} failed ({exit})",
            arguments[0]
        )));
    }
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn parse_status(root: PathBuf, output: &str) -> RepositoryStatus {
    let mut status = RepositoryStatus {
        root,
        head: None,
        branch: None,
        upstream: None,
        dirty: false,
    };
    for field in output.split('\0').filter(|field| !field.is_empty()) {
        if let Some(head) = field.strip_prefix("# branch.oid ") {
            status.head = (head != "(initial)").then(|| head.to_owned());
        } else if let Some(branch) = field.strip_prefix("# branch.head ") {
            status.branch = (branch != "(detached)").then(|| branch.to_owned());
        } else if let Some(upstream) = field.strip_prefix("# branch.upstream ") {
            status.upstream = Some(upstream.to_owned());
        } else if !field.starts_with("# ") {
            status.dirty = true;
            break;
        }
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_detached_and_initial_heads() {
        let detached = parse_status(
            PathBuf::new(),
            "# branch.oid aa\0# branch.head (detached)\0",
        );
        assert_eq!(detached.head.as_deref(), Some("aa"));
        assert!(detached.branch.is_none());

        let initial = parse_status(
            PathBuf::new(),
            "# branch.oid (initial)\0# branch.head main\0",
        );
        assert!(initial.head.is_none());
        assert_eq!(initial.branch.as_deref(), Some("main"));
        assert!(!initial.dirty);
    }

    #[test]
    fn displays_remote_branch_and_detects_changes() {
        let status = parse_status(
            PathBuf::new(),
            "# branch.head topic\0# branch.upstream origin/topic\0? filename\nwith newline\0",
        );
        assert_eq!(status.upstream.as_deref(), Some("origin/topic"));
        assert!(status.dirty);
    }
}
