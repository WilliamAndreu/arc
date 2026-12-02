use super::specification::{ENGINE_COMMIT, VALIDATOR_SHA256};
use crate::git;
use ring::digest::{digest, SHA256};
use std::fmt::Write as _;
use std::io;
use std::path::Path;

const RUNTIME_FILES: &[(&str, &str)] = &[
    (
        "prometheus/__init__.py",
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    ),
    (
        "prometheus/__main__.py",
        "2a7d74477891cb260a004cb6240dc1d2c28043aa27ceaa3e94581306aa12ed90",
    ),
    (
        "prometheus/codex.py",
        "92c4e1b18ffb2a0050e92a90b4c0c5f4220da156e6df7ef011bdc18a5eba409e",
    ),
    (
        "prometheus/execution.py",
        "fa91fae06f4853b3d478dd3a891bd295214bc9a228adeb0c390d77492d4af458",
    ),
    ("prometheus/specification.py", VALIDATOR_SHA256),
    (
        "prometheus/verification.py",
        "d0069069ba9f8b5d2a050089ced977ba4c92cfb35c4837726f49f6c30d32ec1c",
    ),
    (
        "skills/design-review/SKILL.md",
        "164b57fae14a34f50b1853625a8db08d8c0e4316418775ecf7a2ab82c343ed2a",
    ),
    (
        "skills/implement-task/SKILL.md",
        "0987cc56b64b9ce29ddeffdf2ff0aaf55f7782f0f58222affa0e578247b888f5",
    ),
    (
        "skills/review-candidate/SKILL.md",
        "ce57c52b65708ff2d78dcf2ecdcd0b29278ac3c08f5f9bfbc9c6bdfe2f1003ba",
    ),
    (
        "skills/security-review/SKILL.md",
        "642e21785156e50035d1ce373030d0abde7a06e15ed2781cd4cc95a76747f924",
    ),
];

/// A private copy of the pinned runtime. Dropping it removes the copied files.
#[derive(Debug)]
pub struct PinnedRuntime(tempfile::TempDir);

impl PinnedRuntime {
    pub fn prepare(engine: &Path) -> io::Result<Self> {
        let engine = engine.canonicalize()?;
        let directory = tempfile::Builder::new()
            .prefix("arc-prometheus-")
            .tempdir()?;
        for &(name, digest) in RUNTIME_FILES {
            let content = pinned_file(&engine, name, digest)?;
            let target = directory.path().join(name);
            std::fs::create_dir_all(target.parent().expect("pinned runtime file has a parent"))?;
            std::fs::write(target, content)?;
        }
        Ok(Self(directory))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

pub(super) fn pinned_file(engine: &Path, name: &str, expected: &str) -> io::Result<String> {
    let source = git::git(
        engine,
        &[
            "--no-replace-objects",
            "show",
            &format!("{ENGINE_COMMIT}:{name}"),
        ],
    )
    .map_err(|_| io::Error::other(format!("Pinned Prometheus file is unavailable: {name}")))?;
    check_digest(name, source.as_bytes(), expected)?;
    Ok(source)
}

fn check_digest(name: &str, source: &[u8], expected: &str) -> io::Result<()> {
    if sha256(source) != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Pinned Prometheus file did not match its SHA-256: {name}"),
        ));
    }
    Ok(())
}

pub(super) fn sha256(source: &[u8]) -> String {
    let mut actual = String::with_capacity(64);
    for byte in digest(&SHA256, source).as_ref() {
        write!(actual, "{byte:02x}").expect("writing to a String cannot fail");
    }
    actual
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_runtime_content_with_a_different_digest() {
        let empty_digest = RUNTIME_FILES[0].1;
        assert!(check_digest("module.py", b"", empty_digest).is_ok());
        assert_eq!(
            check_digest("module.py", b"modified", empty_digest)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }
}
