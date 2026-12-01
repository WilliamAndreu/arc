//! Read-only review and check summaries from public GitHub repositories.

use super::review::{ChecksState, ReviewOverview, ReviewState, ReviewSummary, ReviewTarget};
use crate::git;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io;
use std::time::{Duration, SystemTime};
use url::Url;

impl ReviewTarget {
    fn api_url(&self, tail: &[&str]) -> Url {
        let mut url = Url::parse("https://api.github.com/").expect("fixed GitHub API origin");
        url.path_segments_mut()
            .expect("GitHub API paths")
            .push("repos")
            .extend(self.repository.split('/'))
            .extend(tail);
        url
    }

    fn fetch_github(self) -> io::Result<ReviewOverview> {
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .https_only(true)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(5)))
                .build(),
        );
        let mut url = self.api_url(&["pulls"]);
        url.query_pairs_mut()
            .append_pair(
                "head",
                &format!(
                    "{}:{}",
                    self.repository.split('/').next().expect("GitHub owner"),
                    self.branch
                ),
            )
            .append_pair("state", "open")
            .append_pair("sort", "updated")
            .append_pair("per_page", "1");
        let pulls: Vec<Pull> = get(&agent, &url)?;
        let review = pulls
            .into_iter()
            .next()
            .map(|pull| self.summarize(&agent, pull));
        Ok(ReviewOverview {
            target: self,
            review,
            fetched_at: SystemTime::now(),
        })
    }

    fn summarize(&self, agent: &ureq::Agent, pull: Pull) -> ReviewSummary {
        let number = pull.number.to_string();
        let state = if pull.draft {
            Some(ReviewState::Draft)
        } else {
            let mut url = self.api_url(&["pulls", &number, "reviews"]);
            url.query_pairs_mut().append_pair("per_page", "100");
            get_page::<Vec<Review>>(agent, &url)
                .ok()
                .filter(|(_, partial)| !partial)
                .map(|(reviews, _)| review_state(reviews))
        };
        let head_revision = git::is_object_id(pull.head.sha.as_bytes()).then_some(pull.head.sha);
        let checks = if let Some(revision) = &head_revision {
            let mut url = self.api_url(&["commits", revision, "check-runs"]);
            url.query_pairs_mut().append_pair("per_page", "100");
            get_page::<CheckRuns>(agent, &url)
                .ok()
                .map(|(runs, partial)| checks_state(runs, partial))
                .unwrap_or(ChecksState::Unavailable)
        } else {
            ChecksState::Unavailable
        };
        let url = Url::parse(&format!(
            "https://github.com/{}/pull/{number}",
            self.repository
        ))
        .expect("validated GitHub repository and numeric pull request");
        ReviewSummary {
            number: pull.number,
            title: pull.title,
            url,
            state,
            checks,
            head_revision,
        }
    }
}

pub(super) fn fetch(target: ReviewTarget) -> io::Result<ReviewOverview> {
    target.fetch_github()
}

fn get<T: serde::de::DeserializeOwned>(agent: &ureq::Agent, url: &Url) -> io::Result<T> {
    get_page(agent, url).map(|(body, _)| body)
}

fn get_page<T: serde::de::DeserializeOwned>(
    agent: &ureq::Agent,
    url: &Url,
) -> io::Result<(T, bool)> {
    let mut response = agent
        .get(url.as_str())
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2026-03-10")
        .header("User-Agent", "Arc-Desktop-Preview")
        .call()
        .map_err(|error| {
            let summary = match error {
                ureq::Error::StatusCode(403 | 429) => "GitHub access is denied or rate limited",
                ureq::Error::StatusCode(404) => "GitHub repository unavailable to public requests",
                _ => "Could not read GitHub review data",
            };
            io::Error::other(summary)
        })?;
    if !response.status().is_success() {
        return Err(io::Error::other("GitHub returned an unexpected response"));
    }
    let partial = response
        .headers()
        .get("link")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("rel=\"next\""));
    response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_json()
        .map(|body| (body, partial))
        .map_err(|_| {
            io::Error::other("GitHub review data was invalid or exceeded the response limit")
        })
}

#[derive(Deserialize)]
struct Pull {
    number: u64,
    title: String,
    draft: bool,
    head: Head,
}
#[derive(Deserialize)]
struct Head {
    sha: String,
}

#[derive(Deserialize)]
struct Review {
    id: u64,
    user: Option<User>,
    state: String,
}
#[derive(Deserialize)]
struct User {
    id: u64,
}

fn review_state(mut reviews: Vec<Review>) -> ReviewState {
    reviews.sort_unstable_by_key(|review| review.id);
    let mut states = BTreeMap::new();
    for review in reviews {
        if let Some(user) = review.user {
            match review.state.as_str() {
                "APPROVED" | "CHANGES_REQUESTED" => {
                    states.insert(user.id, review.state);
                }
                "DISMISSED" => {
                    states.remove(&user.id);
                }
                _ => {}
            }
        }
    }
    if states.values().any(|state| state == "CHANGES_REQUESTED") {
        ReviewState::ChangesRequested
    } else if states.values().any(|state| state == "APPROVED") {
        ReviewState::Approved
    } else {
        ReviewState::AwaitingReview
    }
}

#[derive(Deserialize)]
struct CheckRuns {
    check_runs: Vec<CheckRun>,
}
#[derive(Deserialize)]
struct CheckRun {
    status: String,
    conclusion: Option<String>,
}

fn checks_state(runs: CheckRuns, partial: bool) -> ChecksState {
    let checks = runs.check_runs;
    if checks.iter().any(|check| {
        matches!(
            check.conclusion.as_deref(),
            Some(
                "failure"
                    | "cancelled"
                    | "timed_out"
                    | "action_required"
                    | "startup_failure"
                    | "stale"
            )
        )
    }) {
        ChecksState::Failed
    } else if partial {
        ChecksState::Unavailable
    } else if checks.is_empty() {
        ChecksState::NoneReported
    } else if checks.iter().any(|check| check.status != "completed") {
        ChecksState::Pending
    } else if checks.iter().any(|check| {
        !matches!(
            check.conclusion.as_deref(),
            Some("success" | "neutral" | "skipped")
        )
    }) {
        ChecksState::Unavailable
    } else if checks
        .iter()
        .any(|check| check.conclusion.as_deref() == Some("success"))
    {
        ChecksState::Passed
    } else {
        ChecksState::Complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_latest_decisive_review_per_reviewer() {
        let reviews = serde_json::from_str::<Vec<Review>>(
            r#"[
            {"id": 4, "user": {"id": 11}, "state": "COMMENTED"},
            {"id": 2, "user": {"id": 11}, "state": "CHANGES_REQUESTED"},
            {"id": 1, "user": {"id": 12}, "state": "DISMISSED"},
            {"id": 3, "user": {"id": 11}, "state": "APPROVED"}
        ]"#,
        )
        .unwrap();
        assert_eq!(review_state(reviews), ReviewState::Approved);
    }

    #[test]
    fn accepts_only_public_github_targets_and_encodes_branch_filters() {
        let branch = "feature/é&next".to_owned();
        let target =
            ReviewTarget::from_remote("git@github.com:team/repo.git", branch.clone()).unwrap();
        let mut url = target.api_url(&["pulls"]);
        url.query_pairs_mut()
            .append_pair("head", &format!("team:{branch}"));
        assert_eq!(url.host_str(), Some("api.github.com"));
        assert_eq!(url.path(), "/repos/team/repo/pulls");
        assert_eq!(url.query_pairs().count(), 1);
        assert!(
            ReviewTarget::from_remote("git@internal.github.com:team/repo.git", branch).is_none()
        );
    }

    #[test]
    fn distinguishes_partial_and_failing_check_results() {
        let parse = |text| serde_json::from_str::<CheckRuns>(text).unwrap();
        assert_eq!(
            checks_state(parse(r#"{"check_runs":[]}"#), false),
            ChecksState::NoneReported
        );
        let success = r#"{"check_runs":[{"status":"completed","conclusion":"success"}]}"#;
        assert_eq!(checks_state(parse(success), true), ChecksState::Unavailable);
        assert_eq!(checks_state(parse(success), false), ChecksState::Passed);
        let failure = r#"{"check_runs":[{"status":"completed","conclusion":"failure"},{"status":"queued","conclusion":null}]}"#;
        assert_eq!(checks_state(parse(failure), false), ChecksState::Failed);
    }
}
