//! Append-only operation journal.
//!
//! One JSON object per line. The journal is local-only and never uploaded.
//! Reads tolerate a partially written trailing line so a crash cannot prevent
//! the application from starting.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Scan,
    Cleanup,
    Restore,
    StartupChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRecord {
    pub id: String,
    pub timestamp_unix: i64,
    pub kind: OperationKind,
    pub title: String,
    pub detail: String,
    pub files: u64,
    pub bytes: u64,
    pub success: bool,
    /// True when the user stopped the operation. Older journal files default to
    /// `false`.
    #[serde(default)]
    pub cancelled: bool,
    /// True for a cleanup preview that validated files without removing them.
    /// Older journal files default to `false`.
    #[serde(default)]
    pub dry_run: bool,
}

impl OperationRecord {
    pub fn new(
        kind: OperationKind,
        title: impl Into<String>,
        detail: impl Into<String>,
        files: u64,
        bytes: u64,
        success: bool,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            timestamp_unix: Utc::now().timestamp(),
            kind,
            title: title.into(),
            detail: detail.into(),
            files,
            bytes,
            success,
            cancelled: false,
            dry_run: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HistoryStore {
    path: PathBuf,
}

impl HistoryStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append a record. The record is written as a single line and flushed so
    /// a crash cannot lose an already-reported operation.
    pub fn append(&self, record: &OperationRecord) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| CoreError::io(parent.to_path_buf(), e))?;
        }

        let line = serde_json::to_string(record)
            .map_err(|e| CoreError::Config(format!("could not serialize history: {e}")))?;

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| CoreError::io(self.path.clone(), e))?;
        writeln!(file, "{line}").map_err(|e| CoreError::io(self.path.clone(), e))?;
        file.flush()
            .map_err(|e| CoreError::io(self.path.clone(), e))?;
        Ok(())
    }

    /// Most recent records first. Malformed lines are logged and skipped.
    pub fn recent(&self, limit: usize) -> Vec<OperationRecord> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                tracing::warn!(path = %self.path.display(), %error, "could not read history");
                return Vec::new();
            }
        };

        let mut records: Vec<OperationRecord> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| match serde_json::from_str(line) {
                Ok(record) => Some(record),
                Err(error) => {
                    tracing::warn!(%error, "skipping malformed history entry");
                    None
                }
            })
            .collect();

        records.sort_by_key(|record| std::cmp::Reverse(record.timestamp_unix));
        records.truncate(limit);
        records
    }

    /// Number of recorded operations, used by settings diagnostics.
    pub fn count(&self) -> usize {
        self.recent(usize::MAX).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_and_read_in_reverse_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = HistoryStore::new(dir.path().join("history.jsonl"));

        let mut first = OperationRecord::new(OperationKind::Scan, "First", "", 1, 2, true);
        first.timestamp_unix = 100;
        let mut second = OperationRecord::new(OperationKind::Cleanup, "Second", "", 3, 4, true);
        second.timestamp_unix = 200;

        store.append(&first).unwrap();
        store.append(&second).unwrap();

        let recent = store.recent(10);
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].title, "Second");
        assert_eq!(recent[1].title, "First");
        assert_eq!(store.count(), 2);
    }

    #[test]
    fn malformed_lines_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        fs::write(&path, "not json\n{\"broken\":\n").unwrap();

        let store = HistoryStore::new(&path);
        assert!(store.recent(10).is_empty());

        let record = OperationRecord::new(OperationKind::Cleanup, "Valid", "", 0, 0, true);
        store.append(&record).unwrap();
        assert_eq!(store.recent(10).len(), 1);
    }

    #[test]
    fn missing_file_is_an_empty_history() {
        let dir = tempfile::tempdir().unwrap();
        let store = HistoryStore::new(dir.path().join("absent.jsonl"));
        assert!(store.recent(5).is_empty());
        assert_eq!(store.count(), 0);
    }

    #[test]
    fn older_records_without_cancelled_flag_still_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        fs::write(
            &path,
            r#"{"id":"old","timestamp_unix":1,"kind":"cleanup","title":"Old","detail":"","files":0,"bytes":0,"success":true}"#,
        )
        .unwrap();

        let records = HistoryStore::new(&path).recent(10);
        assert_eq!(records.len(), 1);
        assert!(!records[0].cancelled);
    }
}
