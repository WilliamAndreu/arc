//! Local SQLite persistence for work items.

mod jira;
mod verification;

pub use verification::SavedVerification;

use crate::WorkItem;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA_VERSION: i64 = 5;
const MAX_DECISION_BYTES: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub struct SavedDecision {
    pub id: i64,
    pub source: PathBuf,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkItemId(i64);

impl WorkItemId {
    pub fn new(value: i64) -> Option<Self> {
        (value > 0).then_some(Self(value))
    }

    pub fn value(self) -> i64 {
        self.0
    }
}

#[derive(Debug)]
pub enum StorageError {
    Database(rusqlite::Error),
    UnsupportedSchema(i64),
    InvalidRepositoryPath(PathBuf),
    InvalidRecord,
    MissingWorkItem,
    InvalidDecision,
    UnattachedDecisionSource,
    InvalidVerification,
    UnverifiedRevision,
    UnattachedVerificationSource,
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => write!(f, "Workspace database: {error}"),
            Self::UnsupportedSchema(version) => write!(f, "Unsupported workspace schema {version}"),
            Self::InvalidRepositoryPath(path) => {
                write!(f, "Repository path is not valid UTF-8: {}", path.display())
            }
            Self::InvalidRecord => f.write_str("Invalid work item in workspace database"),
            Self::MissingWorkItem => f.write_str("The work item no longer exists"),
            Self::InvalidDecision => f.write_str("Enter a decision using 1 to 4096 UTF-8 bytes"),
            Self::UnattachedDecisionSource => f.write_str(
                "Attach the source repository to this work item before recording a decision",
            ),
            Self::InvalidVerification => {
                f.write_str("Enter a verification summary using 1 to 1024 UTF-8 bytes")
            }
            Self::UnverifiedRevision => f.write_str("Record verification from a clean Git commit"),
            Self::UnattachedVerificationSource => {
                f.write_str("Attach the repository to this work item before recording verification")
            }
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Database(error) => Some(error),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for StorageError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

pub struct WorkItemStore {
    database: Connection,
}

impl WorkItemStore {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        let mut database = Connection::open(path)?;
        database.busy_timeout(Duration::from_secs(2))?;
        database.pragma_update(None, "foreign_keys", true)?;
        let migration = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = migration.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => migration.execute_batch(
                "CREATE TABLE work_items (id INTEGER PRIMARY KEY, title TEXT NOT NULL);
                 CREATE TABLE repositories (
                     work_item_id INTEGER NOT NULL REFERENCES work_items(id) ON DELETE CASCADE,
                     position INTEGER NOT NULL,
                     path TEXT NOT NULL,
                     PRIMARY KEY (work_item_id, position),
                     UNIQUE (work_item_id, path)
                 );
                 PRAGMA user_version = 1;",
            )?,
            1..=SCHEMA_VERSION => (),
            unexpected => return Err(StorageError::UnsupportedSchema(unexpected)),
        }
        if version < 2 {
            migration.execute_batch(
                "CREATE TABLE assistant_activity (day INTEGER NOT NULL, provider TEXT NOT NULL);
                 CREATE INDEX assistant_activity_day ON assistant_activity(day);
                 PRAGMA user_version = 2;",
            )?;
        }
        if version < 3 {
            migration.execute_batch(
                "CREATE TABLE work_item_decisions (
                     id INTEGER PRIMARY KEY,
                     work_item_id INTEGER NOT NULL REFERENCES work_items(id) ON DELETE CASCADE,
                     source TEXT NOT NULL,
                     body TEXT NOT NULL
                 );
                 CREATE INDEX work_item_decisions_item ON work_item_decisions(work_item_id, id);
                 PRAGMA user_version = 3;",
            )?;
        }
        if version < 4 {
            verification::migrate(&migration)?;
        }
        if version < 5 {
            jira::migrate(&migration)?;
        }
        migration.commit()?;
        Ok(Self { database })
    }

    pub fn create(&mut self, item: &WorkItem) -> Result<WorkItemId, StorageError> {
        let transaction = self.database.transaction()?;
        transaction.execute("INSERT INTO work_items(title) VALUES (?1)", [item.title()])?;
        let id = WorkItemId(transaction.last_insert_rowid());
        Self::insert_repositories(&transaction, id, item)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn replace(&mut self, id: WorkItemId, item: &WorkItem) -> Result<(), StorageError> {
        let transaction = self.database.transaction()?;
        let changed = transaction.execute(
            "UPDATE work_items SET title = ?1 WHERE id = ?2",
            params![item.title(), id.0],
        )?;
        if changed == 0 {
            return Err(StorageError::MissingWorkItem);
        }
        transaction.execute("DELETE FROM repositories WHERE work_item_id = ?1", [id.0])?;
        Self::insert_repositories(&transaction, id, item)?;
        transaction.commit()?;
        Ok(())
    }

    /// Create a well-known work item if it does not already exist.
    pub fn ensure(&mut self, id: WorkItemId, initial: &WorkItem) -> Result<(), StorageError> {
        let transaction = self.database.transaction()?;
        let created = transaction.execute(
            "INSERT INTO work_items(id, title) VALUES (?1, ?2) ON CONFLICT(id) DO NOTHING",
            params![id.0, initial.title()],
        )?;
        if created != 0 {
            Self::insert_repositories(&transaction, id, initial)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Attach one repository without replacing associations from other windows.
    pub fn attach_repository(&mut self, id: WorkItemId, path: &Path) -> Result<(), StorageError> {
        if !path.is_absolute() {
            return Err(StorageError::InvalidRecord);
        }
        let path = path
            .to_str()
            .ok_or_else(|| StorageError::InvalidRepositoryPath(path.to_path_buf()))?;
        self.database.execute(
            "INSERT INTO repositories(work_item_id, position, path)
             VALUES (?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM repositories WHERE work_item_id = ?1), ?2)
             ON CONFLICT(work_item_id, path) DO NOTHING",
            params![id.0, path],
        )?;
        Ok(())
    }

    pub fn load(&mut self, id: WorkItemId) -> Result<Option<WorkItem>, StorageError> {
        let snapshot = self.database.transaction()?;
        let title: Option<String> = snapshot
            .query_row(
                "SELECT title FROM work_items WHERE id = ?1",
                [id.0],
                |row| row.get(0),
            )
            .optional()?;
        let Some(title) = title else {
            return Ok(None);
        };

        let mut item = WorkItem::new(&title).map_err(|_| StorageError::InvalidRecord)?;
        let mut statement = snapshot
            .prepare("SELECT path FROM repositories WHERE work_item_id = ?1 ORDER BY position")?;
        let paths = statement.query_map([id.0], |row| row.get::<_, String>(0))?;
        for path in paths {
            item.attach_repository(Path::new(&path?))
                .map_err(|_| StorageError::InvalidRecord)?;
        }
        Ok(Some(item))
    }

    pub fn record_assistant_start(
        &mut self,
        day: i32,
        provider: crate::assistant::Assistant,
    ) -> Result<(), StorageError> {
        let transaction = self.database.transaction()?;
        transaction.execute(
            "INSERT INTO assistant_activity(day, provider) VALUES (?1, ?2)",
            params![day, provider.executable()],
        )?;
        transaction.execute(
            "DELETE FROM assistant_activity WHERE day < ?1",
            [day.saturating_sub(365)],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Record a confirmed decision and snapshot the repository it came from.
    pub fn record_decision(
        &mut self,
        work_item: WorkItemId,
        source: &Path,
        text: &str,
    ) -> Result<(), StorageError> {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX_DECISION_BYTES || text.contains('\0') {
            return Err(StorageError::InvalidDecision);
        }
        let source = source
            .to_str()
            .ok_or_else(|| StorageError::InvalidRepositoryPath(source.to_path_buf()))?;
        let inserted = self.database.execute(
            "INSERT INTO work_item_decisions(work_item_id, source, body)
             SELECT work_item_id, path, ?3 FROM repositories
             WHERE work_item_id = ?1 AND path = ?2",
            params![work_item.value(), source, text],
        )?;
        if inserted == 0 {
            return Err(StorageError::UnattachedDecisionSource);
        }
        Ok(())
    }

    /// Load the newest 100 decisions, ordered from newest to oldest.
    pub fn recent_decisions(
        &self,
        work_item: WorkItemId,
    ) -> Result<Vec<SavedDecision>, StorageError> {
        let mut statement = self.database.prepare(
            "SELECT id, source, body FROM work_item_decisions
             WHERE work_item_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let rows = statement.query_map([work_item.value()], |row| {
            Ok(SavedDecision {
                id: row.get(0)?,
                source: PathBuf::from(row.get::<_, String>(1)?),
                text: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn recent_assistant_starts(&self, today: i32) -> Result<[u32; 84], StorageError> {
        let from = i64::from(today) - 83;
        let mut counts = [0; 84];
        let mut statement = self.database.prepare(
            "SELECT day, COUNT(*) FROM assistant_activity
             WHERE day BETWEEN ?1 AND ?2 GROUP BY day",
        )?;
        let rows = statement.query_map(params![from, today], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, u32>(1)?))
        })?;
        for row in rows {
            let (day, count) = row?;
            counts[(day - from) as usize] = count;
        }
        Ok(counts)
    }

    fn insert_repositories(
        transaction: &rusqlite::Transaction<'_>,
        id: WorkItemId,
        item: &WorkItem,
    ) -> Result<(), StorageError> {
        let mut insert = transaction.prepare(
            "INSERT INTO repositories(work_item_id, position, path) VALUES (?1, ?2, ?3)",
        )?;
        for (position, path) in item.repositories().iter().enumerate() {
            let path = path
                .to_str()
                .ok_or_else(|| StorageError::InvalidRepositoryPath(path.clone()))?;
            insert.execute(params![id.0, position, path])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_a_work_item_after_reopening_the_database() {
        let folder = tempfile::tempdir().unwrap();
        let database = folder.path().join("workspace.db");
        let mut item = WorkItem::new("Review API contract").unwrap();
        item.attach_repository(&folder.path().join("backend"))
            .unwrap();
        item.attach_repository(&folder.path().join("frontend"))
            .unwrap();
        let id = WorkItemStore::open(&database)
            .unwrap()
            .create(&item)
            .unwrap();

        let mut reopened = WorkItemStore::open(&database).unwrap();
        assert_eq!(reopened.load(id).unwrap(), Some(item));
        assert_eq!(
            reopened
                .load(WorkItemId::new(id.value() + 1).unwrap())
                .unwrap(),
            None
        );
    }

    #[test]
    fn concurrent_connections_do_not_replace_each_others_repositories() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("workspace.db");
        let id = WorkItemId::new(1).unwrap();
        let mut first = WorkItemStore::open(&path).unwrap();
        let mut second = WorkItemStore::open(&path).unwrap();
        let original = WorkItem::new("Original").unwrap();
        first.ensure(id, &original).unwrap();
        second
            .ensure(id, &WorkItem::new("Other title").unwrap())
            .unwrap();

        let backend = folder.path().join("backend");
        let frontend = folder.path().join("frontend");
        first.attach_repository(id, &backend).unwrap();
        second.attach_repository(id, &frontend).unwrap();
        first.attach_repository(id, &backend).unwrap();

        let restored = second.load(id).unwrap().unwrap();
        assert_eq!(restored.title(), "Original");
        assert_eq!(restored.repositories(), &[backend, frontend]);
    }

    #[cfg(unix)]
    #[test]
    fn failed_replace_keeps_previous_record() {
        use std::os::unix::ffi::OsStrExt;
        let folder = tempfile::tempdir().unwrap();
        let mut store = WorkItemStore::open(&folder.path().join("workspace.db")).unwrap();
        let original = WorkItem::new("Original").unwrap();
        let id = store.create(&original).unwrap();

        let mut replacement = WorkItem::new("Replacement").unwrap();
        let invalid = std::ffi::OsStr::from_bytes(b"repo-\xff");
        replacement
            .attach_repository(&folder.path().join(invalid))
            .unwrap();
        assert!(matches!(
            store.replace(id, &replacement),
            Err(StorageError::InvalidRepositoryPath(_))
        ));
        assert_eq!(store.load(id).unwrap(), Some(original));
    }

    #[test]
    fn migrates_existing_work_items_and_groups_activity_by_day() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("workspace.db");
        let mut original = WorkItemStore::open(&path).unwrap();
        let id = original.create(&WorkItem::new("Keep").unwrap()).unwrap();
        original
            .database
            .execute_batch(
                "DROP TABLE work_item_jira;
                 DROP TABLE verification_results;
                 DROP TABLE work_item_decisions;
                 DROP TABLE assistant_activity;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        drop(original);

        let mut store = WorkItemStore::open(&path).unwrap();
        assert_eq!(store.load(id).unwrap().unwrap().title(), "Keep");
        store
            .record_assistant_start(85, crate::assistant::Assistant::Codex)
            .unwrap();
        store
            .record_assistant_start(85, crate::assistant::Assistant::ClaudeCode)
            .unwrap();
        store
            .record_assistant_start(86, crate::assistant::Assistant::Codex)
            .unwrap();
        let counts = store.recent_assistant_starts(86).unwrap();
        assert_eq!(&counts[82..], &[2, 1]);
    }

    #[test]
    fn migrates_decisions_and_recovers_sources_across_repositories() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("workspace.db");
        let backend = folder.path().join("backend");
        let frontend = folder.path().join("frontend");
        let mut item = WorkItem::new("One change across both repositories").unwrap();
        item.attach_repository(&backend).unwrap();
        item.attach_repository(&frontend).unwrap();
        let mut original = WorkItemStore::open(&path).unwrap();
        let id = original.create(&item).unwrap();
        let other_id = original
            .create(&WorkItem::new("Other work item").unwrap())
            .unwrap();
        original
            .database
            .execute_batch(
                "DROP TABLE work_item_jira;
                 DROP TABLE verification_results;
                 DROP TABLE work_item_decisions;
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        drop(original);

        let mut migrated = WorkItemStore::open(&path).unwrap();
        migrated
            .record_decision(id, &backend, "Keep the old endpoint")
            .unwrap();
        migrated
            .record_decision(id, &frontend, "Remove the old client")
            .unwrap();
        assert!(matches!(
            migrated.record_decision(other_id, &backend, "Wrong scope"),
            Err(StorageError::UnattachedDecisionSource)
        ));
        assert!(matches!(
            migrated.record_decision(id, &frontend, " "),
            Err(StorageError::InvalidDecision)
        ));
        drop(migrated);

        let reopened = WorkItemStore::open(&path).unwrap();
        let decisions = reopened.recent_decisions(id).unwrap();
        assert_eq!(decisions.len(), 2);
        assert_eq!(decisions[0].source, frontend);
        assert_eq!(decisions[0].text, "Remove the old client");
        assert_eq!(decisions[1].source, backend);
        assert_eq!(decisions[1].text, "Keep the old endpoint");
        assert!(reopened.recent_decisions(other_id).unwrap().is_empty());
    }

    #[test]
    fn rejects_newer_schema_without_modifying_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("workspace.db");
        let database = Connection::open(&path).unwrap();
        database.pragma_update(None, "user_version", 42).unwrap();

        assert!(matches!(
            WorkItemStore::open(&path),
            Err(StorageError::UnsupportedSchema(42))
        ));
        let version: i64 = database
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 42);
    }
}
