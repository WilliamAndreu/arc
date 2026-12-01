use super::{StorageError, WorkItemId, WorkItemStore};
use crate::git::{self, RepositoryStatus};
use rusqlite::{params, OptionalExtension, Transaction};
use std::path::{Path, PathBuf};

const MAX_SUMMARY_BYTES: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct SavedVerification {
    pub repository: PathBuf,
    pub revision: String,
    pub summary: String,
    pub passed: bool,
    pub recorded_at: i64,
}

impl SavedVerification {
    /// Compare the evidence to a fresh Git status for the same repository.
    pub fn is_current(&self, repository: &RepositoryStatus) -> bool {
        repository.root == self.repository
            && !repository.dirty
            && repository.head.as_deref() == Some(&self.revision)
    }
}

pub(super) fn migrate(migration: &Transaction<'_>) -> rusqlite::Result<()> {
    migration.execute_batch(
        "CREATE TABLE verification_results (
             id INTEGER PRIMARY KEY,
             work_item_id INTEGER NOT NULL REFERENCES work_items(id) ON DELETE CASCADE,
             repository TEXT NOT NULL,
             revision TEXT NOT NULL,
             summary TEXT NOT NULL,
             passed INTEGER NOT NULL CHECK (passed IN (0, 1)),
             recorded_at INTEGER NOT NULL DEFAULT (unixepoch())
         );
         CREATE INDEX verification_results_repository ON verification_results(work_item_id, repository, id);
         PRAGMA user_version = 4;",
    )
}

impl WorkItemStore {
    /// Record a check that a person confirmed for a clean committed revision.
    pub fn record_verification(
        &mut self,
        work_item: WorkItemId,
        repository: &RepositoryStatus,
        summary: &str,
        passed: bool,
    ) -> Result<SavedVerification, StorageError> {
        let summary = summary.trim();
        if summary.is_empty() || summary.len() > MAX_SUMMARY_BYTES || summary.contains('\0') {
            return Err(StorageError::InvalidVerification);
        }
        let revision = repository
            .head
            .as_deref()
            .filter(|value| git::is_object_id(value.as_bytes()) && !repository.dirty)
            .ok_or(StorageError::UnverifiedRevision)?;
        let path = repository
            .root
            .to_str()
            .ok_or_else(|| StorageError::InvalidRepositoryPath(repository.root.clone()))?;
        let recorded_at = self.database.query_row(
            "INSERT INTO verification_results(work_item_id, repository, revision, summary, passed)
             SELECT work_item_id, path, ?3, ?4, ?5 FROM repositories
             WHERE work_item_id = ?1 AND path = ?2
             RETURNING recorded_at",
            params![work_item.value(), path, revision, summary, passed],
            |row| row.get::<_, i64>(0),
        ).optional()?.ok_or(StorageError::UnattachedVerificationSource)?;
        Ok(SavedVerification {
            repository: repository.root.clone(),
            revision: revision.to_owned(),
            summary: summary.to_owned(),
            passed,
            recorded_at,
        })
    }

    pub fn latest_verification(
        &self,
        work_item: WorkItemId,
        repository: &Path,
    ) -> Result<Option<SavedVerification>, StorageError> {
        let path = repository
            .to_str()
            .ok_or_else(|| StorageError::InvalidRepositoryPath(repository.to_path_buf()))?;
        Ok(self
            .database
            .query_row(
                "SELECT revision, summary, passed, recorded_at FROM verification_results
             WHERE work_item_id = ?1 AND repository = ?2 ORDER BY id DESC LIMIT 1",
                params![work_item.value(), path],
                |row| {
                    Ok(SavedVerification {
                        repository: repository.to_path_buf(),
                        revision: row.get(0)?,
                        summary: row.get(1)?,
                        passed: row.get(2)?,
                        recorded_at: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkItem;

    #[test]
    fn restores_verification_from_a_clean_commit_and_flags_changed_revisions() {
        let folder = tempfile::tempdir().unwrap();
        let database = folder.path().join("workspace.db");
        let root = folder.path().join("repo");
        let mut status = RepositoryStatus {
            root: root.clone(),
            head: Some("a".repeat(40)),
            branch: Some("develop".to_owned()),
            upstream: None,
            dirty: false,
        };
        let mut item = WorkItem::new("Verify changes").unwrap();
        item.attach_repository(&root).unwrap();
        let mut old = WorkItemStore::open(&database).unwrap();
        let id = old.create(&item).unwrap();
        old.database
            .execute_batch("DROP TABLE verification_results; PRAGMA user_version = 3;")
            .unwrap();
        drop(old);

        let mut store = WorkItemStore::open(&database).unwrap();
        store
            .record_verification(id, &status, "Workspace tests passed", true)
            .unwrap();
        status.dirty = true;
        assert!(matches!(
            store.record_verification(id, &status, "Uncommitted changes", true),
            Err(StorageError::UnverifiedRevision)
        ));
        let result = store.latest_verification(id, &root).unwrap().unwrap();
        assert!(!result.is_current(&status));
        drop(store);

        let store = WorkItemStore::open(&database).unwrap();
        let result = store.latest_verification(id, &root).unwrap().unwrap();
        assert_eq!(result.summary, "Workspace tests passed");
        assert!(result.passed && result.recorded_at > 0);
        status.dirty = false;
        assert!(result.is_current(&status));
        status.head = Some("b".repeat(40));
        assert!(!result.is_current(&status));
        assert!(store
            .latest_verification(id, folder.path())
            .unwrap()
            .is_none());
    }
}
