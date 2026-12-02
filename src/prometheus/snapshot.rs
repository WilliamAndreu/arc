use crate::git;
use std::io;
use std::path::Path;
use url::Url;

/// A private, shallow Git repository fixed to the reviewed commit.
#[derive(Debug)]
pub struct ProjectSnapshot {
    directory: tempfile::TempDir,
    commit: String,
}

impl ProjectSnapshot {
    /// Capture the chosen commit without checking out files or importing Git
    /// configuration from the project. The caller retains the previewed commit.
    pub fn prepare(project: &Path, commit: &str) -> io::Result<Self> {
        if !git::is_object_id(commit.as_bytes()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "A full Git commit is required",
            ));
        }
        let source = git::inspect_exact(project)?.root;
        let source = Url::from_directory_path(source).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "The project has no usable local Git path",
            )
        })?;
        let directory = tempfile::Builder::new().prefix("arc-project-").tempdir()?;
        let root = directory.path();
        let format = if commit.len() == 64 { "sha256" } else { "sha1" };
        git::git(
            root,
            &[
                "init",
                "--bare",
                "--template=",
                &format!("--object-format={format}"),
            ],
        )?;
        git::git(
            root,
            &[
                "--no-replace-objects",
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.file.allow=always",
                "fetch",
                "--depth=1",
                "--no-tags",
                "--no-recurse-submodules",
                "--no-write-fetch-head",
                "--no-auto-maintenance",
                "--",
                source.as_str(),
                commit,
            ],
        )?;
        git::git(root, &["update-ref", "--no-deref", "HEAD", commit])?;
        let actual = git::git(
            root,
            &[
                "--no-replace-objects",
                "rev-parse",
                "--verify",
                "HEAD^{commit}",
            ],
        )?;
        if !actual.trim().eq_ignore_ascii_case(commit) {
            return Err(io::Error::other(
                "The snapshot does not match the selected commit",
            ));
        }
        Ok(Self {
            directory,
            commit: actual.trim().to_owned(),
        })
    }

    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_keeps_the_approved_commit_without_worktree_files() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        git::git(root, &["init", "--template="]).unwrap();
        std::fs::write(root.join("tracked.txt"), "approved").unwrap();
        commit_file(root);
        let approved = git::inspect(root).unwrap().head.unwrap();

        std::fs::write(root.join("tracked.txt"), "newer commit").unwrap();
        commit_file(root);
        std::fs::write(root.join("tracked.txt"), "worktree edit").unwrap();
        std::fs::write(root.join("private.txt"), "untracked file").unwrap();
        let before = git::inspect(root).unwrap();

        let snapshot = ProjectSnapshot::prepare(root, &approved).unwrap();
        let path = snapshot.path().to_path_buf();
        assert_eq!(snapshot.commit(), approved);
        assert_eq!(
            git::git(&path, &["show", "HEAD:tracked.txt"]).unwrap(),
            "approved"
        );
        assert!(!path.join("tracked.txt").exists());
        assert!(!path.join("private.txt").exists());
        assert!(git::git(&path, &["cat-file", "-e", "HEAD:private.txt"]).is_err());
        assert_eq!(git::inspect(root).unwrap(), before);
        drop(snapshot);
        assert!(!path.exists());
    }

    fn commit_file(root: &Path) {
        git::git(root, &["add", "--", "tracked.txt"]).unwrap();
        git::git(
            root,
            &[
                "-c",
                "user.name=Arc Test",
                "-c",
                "user.email=arc@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=",
                "commit",
                "-m",
                "Record project revision",
            ],
        )
        .unwrap();
    }
}
