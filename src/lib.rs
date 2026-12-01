pub mod observability;
pub mod storage;

use std::path::{Path, PathBuf};

pub mod assistant;

#[derive(Debug, PartialEq, Eq)]
pub enum WorkItemError {
    EmptyTitle,
    RelativeRepositoryPath,
}

/// Local work shared by repository sessions. External issue links are optional.
#[derive(Debug, PartialEq, Eq)]
pub struct WorkItem {
    title: String,
    repositories: Vec<PathBuf>,
}

impl WorkItem {
    pub fn new(title: &str) -> Result<Self, WorkItemError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(WorkItemError::EmptyTitle);
        }
        Ok(Self {
            title: title.to_owned(),
            repositories: Vec::new(),
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn repositories(&self) -> &[PathBuf] {
        &self.repositories
    }

    /// Associate an absolute path resolved by the repository adapter.
    /// Returns whether the association was newly inserted.
    pub fn attach_repository(&mut self, root: &Path) -> Result<bool, WorkItemError> {
        if !root.is_absolute() {
            return Err(WorkItemError::RelativeRepositoryPath);
        }
        if self.repositories.iter().any(|existing| existing == root) {
            return Ok(false);
        }
        self.repositories.push(root.to_path_buf());
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_blank_titles() {
        assert_eq!(WorkItem::new(" \t"), Err(WorkItemError::EmptyTitle));
    }

    #[test]
    fn rejects_relative_repository_paths() {
        let mut item = WorkItem::new("Review changes").unwrap();
        assert_eq!(
            item.attach_repository(Path::new("backend")),
            Err(WorkItemError::RelativeRepositoryPath)
        );
        assert!(item.repositories().is_empty());
    }

    #[test]
    fn attaches_multiple_repositories_without_duplicates() {
        let root = std::env::current_dir().unwrap();
        let frontend = root.join("frontend");
        let backend = root.join("backend");
        let mut item = WorkItem::new(" Review changes ").unwrap();
        assert_eq!(item.title(), "Review changes");
        assert_eq!(item.attach_repository(&frontend), Ok(true));
        assert_eq!(item.attach_repository(&backend), Ok(true));
        assert_eq!(item.attach_repository(&frontend), Ok(false));
        assert_eq!(item.repositories(), &[frontend, backend]);
    }
}

mod executable;
pub mod git;
pub mod integrations;
pub mod prometheus;
