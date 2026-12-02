//! Read-only decoding for Prometheus candidate-run summaries.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::Read;
#[cfg(target_os = "linux")]
mod execution;
#[cfg(target_os = "linux")]
pub use execution::RunExecution;
mod preparation;
mod runtime;
mod snapshot;
mod specification;
pub use preparation::PreparedRun;
pub use runtime::PinnedRuntime;
pub use snapshot::ProjectSnapshot;
pub use specification::{validate_specification, ValidatedSpecification, ENGINE_COMMIT};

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
    pub design: Option<ReviewSummary>,
    pub tasks: BTreeMap<String, TaskSummary>,
    pub verification: Option<Verification>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct TaskSummary {
    pub status: TaskStatus,
    #[serde(default)]
    pub attempts: Vec<AttemptSummary>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AttemptSummary {
    pub implementation_skill_sha256: Option<SkillHash>,
    pub review: Option<ReviewSummary>,
    pub security_review: Option<ReviewSummary>,
    #[serde(default, rename = "error", deserialize_with = "has_reported_error")]
    pub failure_recorded: bool,
}

fn has_reported_error<'de, D: serde::Deserializer<'de>>(value: D) -> Result<bool, D::Error> {
    Ok(Option::<serde::de::IgnoredAny>::deserialize(value)?.is_some())
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct ReviewSummary {
    pub verdict: Verdict,
    pub skill_sha256: SkillHash,
    #[serde(default)]
    pub findings: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approved,
    ChangesRequested,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct SkillHash(String);

impl SkillHash {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SkillHash {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(Self(value))
        } else {
            Err("invalid Prometheus skill SHA-256")
        }
    }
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
    pub cases: Option<Vec<VerificationCase>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct VerificationCase {
    pub case: usize,
    pub passed: bool,
}

impl Verification {
    fn has_consistent_cases(&self) -> bool {
        self.cases.as_ref().is_none_or(|cases| {
            (1..=20).contains(&cases.len())
                && cases
                    .iter()
                    .enumerate()
                    .all(|(index, case)| case.case == index + 1)
                && self.passed == cases.iter().all(|case| case.passed)
        })
    }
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
    if summary
        .verification
        .as_ref()
        .is_some_and(|verification| !verification.has_consistent_cases())
    {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "Inconsistent Prometheus verification cases",
        ));
    }
    Ok(summary)
}

#[cfg(target_os = "linux")]
mod process;
#[cfg(target_os = "linux")]
pub use process::RunProcess;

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
        assert_eq!(
            summary.verification,
            Some(Verification {
                passed: true,
                cases: None
            })
        );
    }

    #[test]
    fn reads_reported_skill_hashes_for_each_attempt() {
        let hash = "a".repeat(64);
        let payload = serde_json::json!({
            "base_commit": "0".repeat(40),
            "status": "blocked",
            "design": {"verdict": "approved", "skill_sha256": hash},
            "tasks": {"task": {"status": "blocked", "attempts": [
                {"error": "engine timeout"},
                {"implementation_skill_sha256": hash, "review": {
                    "verdict": "changes_requested", "skill_sha256": hash,
                    "findings": ["Document the expected package metadata"]
                }}
            ]}}
        });
        let report = read_summary(payload.to_string().as_bytes()).unwrap();
        let attempts = &report.tasks["task"].attempts;
        assert_eq!(attempts.len(), 2);
        assert!(attempts[0].implementation_skill_sha256.is_none());
        assert!(attempts[0].failure_recorded);
        assert!(!attempts[1].failure_recorded);
        let review = attempts[1].review.as_ref().unwrap();
        assert_eq!(review.verdict, Verdict::ChangesRequested);
        assert_eq!(review.findings, ["Document the expected package metadata"]);
        assert!(report.design.as_ref().unwrap().findings.is_empty());
        assert_eq!(review.skill_sha256.as_str(), hash);

        let mut malformed = payload;
        malformed["design"]["skill_sha256"] = serde_json::json!("short");
        assert!(read_summary(malformed.to_string().as_bytes()).is_err());
    }

    #[test]
    fn reads_acceptance_case_results_and_rejects_an_inconsistent_summary() {
        let payload = serde_json::json!({
            "base_commit": "0".repeat(40),
            "status": "blocked",
            "tasks": {},
            "verification": {"passed": false, "cases": [
                {"case": 1, "passed": true}, {"case": 2, "passed": false}
            ]}
        });
        let report = read_summary(payload.to_string().as_bytes()).unwrap();
        assert_eq!(
            report.verification.unwrap().cases.unwrap()[1],
            VerificationCase {
                case: 2,
                passed: false
            }
        );
        let mut malformed = payload;
        malformed["verification"]["passed"] = serde_json::json!(true);
        assert!(read_summary(malformed.to_string().as_bytes()).is_err());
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
