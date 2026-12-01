use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 512 * 1024;

pub fn review_text(bytes: Vec<u8>) -> io::Result<String> {
    if bytes.len() as u64 > MAX_BYTES || bytes.contains(&0) {
        return Err(io::Error::other(
            "The Git version exceeds the text review limits",
        ));
    }
    String::from_utf8(bytes).map_err(|_| io::Error::other("The Git version is not UTF-8 text"))
}

pub struct Document {
    pub path: PathBuf,
    pub original: String,
    pub saved: String,
    pub text: String,
}

fn read_text(path: &Path) -> io::Result<String> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("Choose a regular text file"));
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("Choose a regular text file"));
    }
    let mut text = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(io::Error::other(
            "The file exceeds the prototype's 512 KiB limit",
        ));
    }
    if text.contains('\0') {
        return Err(io::Error::other("Choose a UTF-8 text file"));
    }
    Ok(text)
}

pub fn compare_disk(path: &Path) -> io::Result<String> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other(
            "The file on disk is no longer a regular file",
        ));
    }
    read_text(path)
}

impl Document {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_resolved(fs::canonicalize(path)?)
    }

    pub fn open_in_repository(root: &Path, path: &Path) -> io::Result<Self> {
        let root = fs::canonicalize(root)?;
        let path = fs::canonicalize(root.join(path))?;
        if !path.starts_with(&root) {
            return Err(io::Error::other("The file points outside the repository"));
        }
        Self::open_resolved(path)
    }

    fn open_resolved(path: PathBuf) -> io::Result<Self> {
        let text = read_text(&path)?;
        Ok(Self {
            path,
            original: text.clone(),
            saved: text.clone(),
            text,
        })
    }

    pub fn dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn save(&mut self) -> io::Result<()> {
        self.save_checked(None)
    }

    pub fn save_over_snapshot(&mut self, known_disk: &str) -> io::Result<()> {
        self.save_checked(Some(known_disk))
    }

    fn save_checked(&mut self, known_disk: Option<&str>) -> io::Result<()> {
        if self.text.len() as u64 > MAX_BYTES || self.text.contains('\0') {
            return Err(io::Error::other(
                "Save requires UTF-8 text within the 512 KiB prototype limit",
            ));
        }
        let parent = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("Missing parent folder"))?;
        let metadata = fs::symlink_metadata(&self.path)?;
        let expected = known_disk.unwrap_or(&self.saved);
        if !metadata.is_file() || read_text(&self.path)? != expected {
            return Err(io::Error::other(
                "This file changed on disk. Keep your edits and compare them before saving.",
            ));
        }
        let mut replacement = tempfile::NamedTempFile::new_in(parent)?;
        replacement
            .as_file()
            .set_permissions(metadata.permissions())?;
        replacement.write_all(self.text.as_bytes())?;
        replacement.as_file().sync_all()?;
        if !fs::symlink_metadata(&self.path)?.is_file() || read_text(&self.path)? != expected {
            return Err(io::Error::other("This file changed while saving"));
        }
        replacement.persist(&self.path)?;
        self.saved.clone_from(&self.text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_files_within_the_repository_from_review() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("repo");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("inside.txt"), "inside").unwrap();
        fs::write(folder.path().join("outside.txt"), "outside").unwrap();

        assert_eq!(
            Document::open_in_repository(&root, Path::new("inside.txt"))
                .unwrap()
                .text,
            "inside"
        );
        assert!(Document::open_in_repository(&root, Path::new("../outside.txt")).is_err());
    }

    #[test]
    fn saves_without_changing_original_diff_base() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sample.rs");
        fs::write(&path, "old").unwrap();
        let mut document = Document::open(&path).unwrap();
        document.text = "new".to_owned();
        document.save().unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "new");
        assert_eq!(document.original, "old");
        assert!(!document.dirty());
    }

    #[test]
    fn keeps_external_changes_and_unsaved_buffer() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sample.rs");
        fs::write(&path, "old").unwrap();
        let mut document = Document::open(&path).unwrap();
        document.text = "mine".to_owned();
        fs::write(&path, "theirs").unwrap();
        assert!(document.save().is_err());
        assert_eq!(compare_disk(&path).unwrap(), "theirs");
        assert_eq!(fs::read_to_string(path).unwrap(), "theirs");
        assert_eq!(document.text, "mine");
        assert!(document.dirty());
    }

    #[test]
    fn saves_over_only_the_external_version_the_user_compared() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("sample.rs");
        fs::write(&path, "old").unwrap();
        let mut document = Document::open(&path).unwrap();
        document.text = "mine".to_owned();

        fs::write(&path, "external").unwrap();
        let seen = compare_disk(&path).unwrap();
        fs::write(&path, "later").unwrap();
        assert!(document.save_over_snapshot(&seen).is_err());
        assert_eq!(compare_disk(&path).unwrap(), "later");
        assert!(document.dirty());

        let seen = compare_disk(&path).unwrap();
        document.save_over_snapshot(&seen).unwrap();
        assert_eq!(compare_disk(&path).unwrap(), "mine");
        assert!(!document.dirty());
    }
}
