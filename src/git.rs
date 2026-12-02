//! Read-only Git inspection for local workspace repositories.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_GIT_OUTPUT: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryStatus {
    pub root: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub dirty: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: PathBuf,
    pub index_status: u8,
    pub worktree_status: u8,
}

/// Read staged, unstaged, and untracked paths relative to a repository root.
/// A rename is represented by its removed and added paths.
pub fn changed_files(root: &Path) -> io::Result<Vec<ChangedFile>> {
    let output = git_bytes_at_root(
        root,
        &[
            "status",
            "--porcelain=v1",
            "--no-renames",
            "--untracked-files=all",
            "-z",
        ],
    )?;
    parse_nul_records(&output, parse_changed_file)
}

/// List the paths in the index and unignored paths in the working tree.
pub fn repository_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let output = git_bytes_at_root(
        root,
        &[
            "ls-files",
            "--full-name",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ],
    )?;
    let mut paths = parse_nul_records(&output, parse_repository_path)?;
    paths.sort_unstable();
    paths.dedup();
    Ok(paths)
}

fn parse_nul_records<T>(
    output: &[u8],
    parse: impl FnMut(&[u8]) -> io::Result<T>,
) -> io::Result<Vec<T>> {
    if output.is_empty() {
        return Ok(Vec::new());
    }
    let records = output
        .strip_suffix(&[0])
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Unterminated Git output"))?;
    records.split(|byte| *byte == 0).map(parse).collect()
}

/// Read a regular file at a resolved commit. A path absent at the commit has no base.
pub fn file_at_revision(root: &Path, revision: &str, path: &Path) -> io::Result<Option<Vec<u8>>> {
    if !is_object_id(revision.as_bytes()) || !is_repository_path(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Review requires a commit ID and a repository-relative path",
        ));
    }
    let mut git_path = OsString::new();
    for component in path.components() {
        if !git_path.is_empty() {
            git_path.push("/");
        }
        git_path.push(component.as_os_str());
    }
    let listing = git_bytes_at_root(
        root,
        &[
            OsStr::new("--no-replace-objects"),
            OsStr::new("--literal-pathspecs"),
            OsStr::new("ls-tree"),
            OsStr::new("--full-tree"),
            OsStr::new("-z"),
            OsStr::new(revision),
            OsStr::new("--"),
            &git_path,
        ],
    )?;
    if listing.is_empty() {
        return Ok(None);
    }
    let (metadata, _) = listing.split_at(
        listing
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid Git tree entry"))?,
    );
    let fields = metadata.split(|byte| *byte == b' ').collect::<Vec<_>>();
    let [b"100644" | b"100755", b"blob", object] = fields.as_slice() else {
        return Err(io::Error::other("The revision path is not a regular file"));
    };
    if !is_object_id(object) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid Git blob ID",
        ));
    }
    let object = std::str::from_utf8(object).expect("Git object ID is ASCII hex");
    git_bytes_at_root(root, &["--no-replace-objects", "cat-file", "blob", object]).map(Some)
}

pub(crate) fn is_object_id(value: &[u8]) -> bool {
    matches!(value.len(), 40 | 64) && value.iter().all(u8::is_ascii_hexdigit)
}

fn is_repository_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

fn parse_changed_file(record: &[u8]) -> io::Result<ChangedFile> {
    let [index_status, worktree_status, b' ', path @ ..] = record else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid Git status record",
        ));
    };
    Ok(ChangedFile {
        path: parse_repository_path(path)?,
        index_status: *index_status,
        worktree_status: *worktree_status,
    })
}

fn parse_repository_path(path: &[u8]) -> io::Result<PathBuf> {
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(path))
    };
    #[cfg(not(unix))]
    let path = PathBuf::from(
        std::str::from_utf8(path)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?,
    );
    if !is_repository_path(&path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid Git repository path",
        ));
    }
    Ok(path)
}

/// Resolve the repository root and inspect its working tree without updating the index.
pub fn inspect(directory: &Path) -> io::Result<RepositoryStatus> {
    inspect_root(repository_root(directory)?)
}

/// Inspect only the approved root, including for a linked worktree.
pub fn inspect_exact(directory: &Path) -> io::Result<RepositoryStatus> {
    inspect_root(check_repository_root(directory)?)
}

/// Reject Git's fallback to an ancestor or configured alternate worktree.
fn check_repository_root(directory: &Path) -> io::Result<PathBuf> {
    let root = repository_root(directory)?;
    if root.canonicalize()? != directory.canonicalize()? {
        return Err(io::Error::other("Git resolved a different repository root"));
    }
    Ok(root)
}

fn repository_root(directory: &Path) -> io::Result<PathBuf> {
    let root = git(directory, &["rev-parse", "--show-toplevel"])?;
    let root = PathBuf::from(root.trim_end_matches(['\r', '\n']));
    if !root.is_absolute() {
        return Err(io::Error::other(
            "Git did not return an absolute repository root",
        ));
    }
    Ok(root)
}

fn inspect_root(root: PathBuf) -> io::Result<RepositoryStatus> {
    let status = git_at_root(&root, &["status", "--porcelain=v2", "--branch", "-z"])?;
    Ok(parse_status(root, &status))
}

pub(crate) fn git(directory: &Path, arguments: &[&str]) -> io::Result<String> {
    String::from_utf8(git_bytes(directory, arguments)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(crate) fn git_at_root(root: &Path, arguments: &[&str]) -> io::Result<String> {
    String::from_utf8(git_bytes_at_root(root, arguments)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn git_bytes_at_root(root: &Path, arguments: &[impl AsRef<OsStr>]) -> io::Result<Vec<u8>> {
    let arguments: Vec<_> = [OsStr::new("--git-dir=.git"), OsStr::new("--work-tree=.")]
        .into_iter()
        .chain(arguments.iter().map(AsRef::as_ref))
        .collect();
    git_bytes(root, &arguments)
}

fn git_bytes(directory: &Path, arguments: &[impl AsRef<OsStr>]) -> io::Result<Vec<u8>> {
    let mut command = Command::new(crate::executable::resolve("git", directory)?);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_SHALLOW_FILE",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        command.env_remove(key);
    }
    let mut process = command
        .env("GIT_NO_LAZY_FETCH", "1")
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
        return Err(io::Error::other("Git output exceeds the workspace limit"));
    }
    if !exit.success() {
        return Err(io::Error::other(format!("Git inspection failed ({exit})")));
    }
    Ok(bytes)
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
    fn lists_tracked_and_unignored_paths_for_the_file_tree() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        git(root, &["init"]).unwrap();
        assert!(repository_files(root).unwrap().is_empty());

        std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
        std::fs::write(root.join("tracked file.txt"), "tracked").unwrap();
        git(root, &["add", "--", "tracked file.txt"]).unwrap();
        std::fs::create_dir(root.join("nested")).unwrap();
        std::fs::write(root.join("nested/untracked.txt"), "new").unwrap();
        std::fs::write(root.join("nested/omit.log"), "ignored").unwrap();

        assert_eq!(
            repository_files(root).unwrap(),
            [
                PathBuf::from(".gitignore"),
                PathBuf::from("nested").join("untracked.txt"),
                PathBuf::from("tracked file.txt"),
            ],
        );
    }

    #[test]
    fn reads_literal_paths_at_the_requested_revision() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        git(root, &["init"]).unwrap();
        let path = PathBuf::from("src").join("[sample].txt");
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join(&path), "committed").unwrap();
        git(root, &["add", "--", "."]).unwrap();
        git(
            root,
            &[
                "-c",
                "user.name=Arc Test",
                "-c",
                "user.email=arc@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-m",
                "Record baseline",
            ],
        )
        .unwrap();
        let revision = git(root, &["rev-parse", "HEAD"]).unwrap();
        std::fs::write(root.join(&path), "working tree").unwrap();
        assert_eq!(
            file_at_revision(root, revision.trim(), &path).unwrap(),
            Some(b"committed".to_vec())
        );
        assert_eq!(
            file_at_revision(root, revision.trim(), Path::new("missing.txt")).unwrap(),
            None
        );
        assert!(file_at_revision(root, "HEAD", &path).is_err());
        assert!(file_at_revision(root, revision.trim(), Path::new("../outside")).is_err());
    }

    #[test]
    fn reads_staged_and_untracked_paths_from_git() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        git(root, &["init"]).unwrap();
        assert!(changed_files(root).unwrap().is_empty());

        std::fs::write(root.join("staged file.txt"), "staged").unwrap();
        git(root, &["add", "--", "staged file.txt"]).unwrap();
        std::fs::write(root.join("staged file.txt"), "modified").unwrap();
        std::fs::create_dir(root.join("new")).unwrap();
        std::fs::write(root.join("new/untracked.txt"), "new").unwrap();

        let files = changed_files(root).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.contains(&ChangedFile {
            path: PathBuf::from("staged file.txt"),
            index_status: b'A',
            worktree_status: b'M',
        }));
        assert!(files.contains(&ChangedFile {
            path: PathBuf::from("new").join("untracked.txt"),
            index_status: b'?',
            worktree_status: b'?',
        }));
    }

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

    #[test]
    fn exact_inspection_accepts_linked_worktrees_and_rejects_ancestor_fallback() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "--template="]).unwrap();
        git(
            &root,
            &[
                "-c",
                "user.name=Arc",
                "-c",
                "user.email=arc@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-m",
                "Fixture",
            ],
        )
        .unwrap();
        let linked = temporary.path().join("linked");
        git(
            &root,
            &["worktree", "add", "--detach", linked.to_str().unwrap()],
        )
        .unwrap();
        assert!(linked.join(".git").is_file());
        assert!(inspect_exact(&linked).unwrap().head.is_some());
        let nested = root.join("nested");
        std::fs::create_dir(&nested).unwrap();
        assert!(inspect_exact(&nested).is_err());
        assert!(changed_files(&nested).is_err());
    }
}
