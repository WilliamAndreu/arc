//! Read-only decoding for Prometheus candidate-run summaries.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::Read;

const MAX_REPORT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    CandidateReviewed,
    Verified,
    Blocked,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct RunSummary {
    pub base_commit: String,
    pub status: RunStatus,
    pub tasks: BTreeMap<String, TaskSummary>,
    pub verification: Option<Verification>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct TaskSummary {
    pub status: TaskStatus,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Reviewed,
    Blocked,
    BlockedDependency,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Verification {
    pub passed: bool,
}

/// Reads metadata only. Proposed file edits remain outside the summary.
pub fn read_summary(input: impl Read) -> std::io::Result<RunSummary> {
    use std::io::{Error, ErrorKind};
    let mut bytes = Vec::new();
    input.take(MAX_REPORT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "Prometheus report exceeds 8 MiB",
        ));
    }
    let summary: RunSummary = serde_json::from_slice(&bytes)
        .map_err(|error| Error::new(ErrorKind::InvalidData, error))?;
    if !matches!(summary.base_commit.len(), 40 | 64)
        || !summary
            .base_commit
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "Invalid Prometheus base commit",
        ));
    }
    if summary.status == RunStatus::Verified
        && !summary
            .verification
            .as_ref()
            .is_some_and(|verification| verification.passed)
    {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "Verified runs require passing evidence",
        ));
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_summary_from_candidate_report() {
        let report = br#"{
          "base_commit":"0123456789abcdef0123456789abcdef01234567",
          "status":"verified",
          "tasks":{"one":{"status":"reviewed","edits":{"src/example.rs":"candidate"}}},
          "verification":{"passed":true}
        }"#;
        let summary = read_summary(&report[..]).unwrap();
        assert_eq!(summary.status, RunStatus::Verified);
        assert_eq!(summary.tasks["one"].status, TaskStatus::Reviewed);
        assert_eq!(summary.verification, Some(Verification { passed: true }));
    }

    #[test]
    fn rejects_verified_claims_without_evidence() {
        let report = br#"{"base_commit":"0123456789abcdef0123456789abcdef01234567","status":"verified","tasks":{}}"#;
        assert!(read_summary(&report[..]).is_err());
    }

    #[test]
    fn rejects_oversized_reports() {
        let input = std::io::repeat(b' ').take(MAX_REPORT_BYTES + 1);
        assert_eq!(
            read_summary(input).unwrap_err().kind(),
            std::io::ErrorKind::InvalidData
        );
    }
}
