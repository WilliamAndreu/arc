use super::{StorageError, WorkItemId, WorkItemStore};
use crate::integrations::jira::IssueTarget;
use rusqlite::{params, OptionalExtension, Transaction};

pub(super) fn migrate(migration: &Transaction<'_>) -> rusqlite::Result<()> {
    migration.execute_batch(
        "CREATE TABLE work_item_jira (
             work_item_id INTEGER PRIMARY KEY REFERENCES work_items(id) ON DELETE CASCADE,
             site TEXT NOT NULL,
             issue_key TEXT NOT NULL
         );
         PRAGMA user_version = 5;",
    )
}

impl WorkItemStore {
    pub fn jira_link(&self, work_item: WorkItemId) -> Result<Option<IssueTarget>, StorageError> {
        let link = self
            .database
            .query_row(
                "SELECT site, issue_key FROM work_item_jira WHERE work_item_id = ?1",
                [work_item.value()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        link.map(|(site, key)| {
            IssueTarget::new(&site, &key).map_err(|_| StorageError::InvalidRecord)
        })
        .transpose()
    }

    pub fn set_jira_link(
        &mut self,
        work_item: WorkItemId,
        target: Option<&IssueTarget>,
    ) -> Result<(), StorageError> {
        if let Some(target) = target {
            let rows = self.database.execute(
                "INSERT INTO work_item_jira(work_item_id, site, issue_key)
                 SELECT id, ?2, ?3 FROM work_items WHERE id = ?1
                 ON CONFLICT(work_item_id) DO UPDATE SET site = excluded.site, issue_key = excluded.issue_key",
                params![work_item.value(), target.site(), target.key()],
            )?;
            if rows == 0 {
                return Err(StorageError::MissingWorkItem);
            }
        } else {
            self.database.execute(
                "DELETE FROM work_item_jira WHERE work_item_id = ?1",
                [work_item.value()],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkItem;

    #[test]
    fn restores_and_removes_a_link_without_affecting_other_work_items() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("workspace.db");
        let mut store = WorkItemStore::open(&file).unwrap();
        let item = WorkItem::new("Track release").unwrap();
        let first = store.create(&item).unwrap();
        let other = store.create(&item).unwrap();
        let target = IssueTarget::new("https://team.atlassian.net", "team-123").unwrap();
        store.set_jira_link(first, Some(&target)).unwrap();
        drop(store);

        let mut store = WorkItemStore::open(&file).unwrap();
        assert_eq!(store.jira_link(first).unwrap(), Some(target));
        assert!(store.jira_link(other).unwrap().is_none());
        store.set_jira_link(first, None).unwrap();
        assert!(store.jira_link(first).unwrap().is_none());
    }
}
