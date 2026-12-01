use super::review::{ChecksState, ReviewOverview, ReviewState, ReviewSummary, ReviewTarget};
use serde::Deserialize;
use std::{
    io,
    time::{Duration, SystemTime},
};
use url::Url;

pub(super) fn fetch(target: ReviewTarget) -> io::Result<ReviewOverview> {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(5)))
            .build(),
    );
    let canonical_repository = target.repository_name().to_ascii_lowercase();
    let (workspace, repository) = canonical_repository
        .split_once('/')
        .expect("validated Bitbucket repository path");
    let mut endpoint = Url::parse("https://api.bitbucket.org/").expect("fixed Bitbucket origin");
    endpoint
        .path_segments_mut()
        .expect("Bitbucket API paths")
        .extend(["2.0", "repositories", workspace, repository, "pullrequests"]);
    let mut list_url = endpoint.clone();
    let branch = serde_json::to_string(&target.branch).expect("serializable branch name");
    let repository_name =
        serde_json::to_string(&canonical_repository).expect("serializable repository name");
    let filter = format!(
        "source.branch.name = {branch} AND source.repository.full_name = {repository_name}"
    );
    list_url.query_pairs_mut().extend_pairs([
        ("state", "OPEN"),
        ("q", filter.as_str()),
        ("sort", "-updated_on"),
        ("pagelen", "10"),
        ("fields", "next,values.id,values.title,values.state,values.draft,values.source.branch.name,values.source.repository.full_name,values.source.commit.hash"),
    ]);
    let page: Page<Pull> = get(&agent, &list_url)?;
    let matched = page.values.into_iter().find(|pull| {
        pull.state == "OPEN"
            && pull.source.branch.name == target.branch
            && pull.source.repository.as_ref().is_some_and(|repository| {
                repository
                    .full_name
                    .eq_ignore_ascii_case(target.repository_name())
            })
    });
    if matched.is_none() && page.next.is_some() {
        return Err(io::Error::other(
            "Bitbucket returned too many pull requests for this branch",
        ));
    }
    let review = matched.map(|pull| summarize(&agent, &target, endpoint, pull));
    Ok(ReviewOverview {
        target,
        review,
        fetched_at: SystemTime::now(),
    })
}

fn summarize(
    agent: &ureq::Agent,
    target: &ReviewTarget,
    mut url: Url,
    pull: Pull,
) -> ReviewSummary {
    let number = pull.id.to_string();
    url.path_segments_mut()
        .expect("Bitbucket API paths")
        .push(&number);
    let state = if pull.draft {
        Some(ReviewState::Draft)
    } else {
        get::<Details>(agent, &url)
            .ok()
            .and_then(|details| details.participants)
            .map(|participants| review_state(&participants))
    };
    let head_revision = pull
        .source
        .commit
        .and_then(|commit| commit.hash)
        .filter(|hash| {
            (12..=40).contains(&hash.len()) && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
    let checks = head_revision
        .as_ref()
        .map_or(ChecksState::Unavailable, |head| {
            url.path_segments_mut()
                .expect("Bitbucket API paths")
                .pop()
                .pop()
                .extend(["commit", head, "statuses"]);
            get::<Page<Status>>(agent, &url)
                .ok()
                .map_or(ChecksState::Unavailable, check_state)
        });
    let url = Url::parse(&format!(
        "https://bitbucket.org/{}/pull-requests/{number}",
        target.repository_name()
    ))
    .expect("validated Bitbucket path and numeric pull request");
    ReviewSummary {
        number: pull.id,
        title: pull.title,
        url,
        state,
        checks,
        head_revision,
    }
}

fn review_state(participants: &[Participant]) -> ReviewState {
    if participants
        .iter()
        .any(|participant| participant.state.as_deref() == Some("changes_requested"))
    {
        ReviewState::ChangesRequested
    } else if participants.iter().any(|participant| participant.approved) {
        ReviewState::Approved
    } else {
        ReviewState::AwaitingReview
    }
}

fn check_state(page: Page<Status>) -> ChecksState {
    if page
        .values
        .iter()
        .any(|status| matches!(status.state.as_str(), "FAILED" | "STOPPED"))
    {
        ChecksState::Failed
    } else if page.next.is_some() {
        ChecksState::Unavailable
    } else if page
        .values
        .iter()
        .any(|status| status.state == "INPROGRESS")
    {
        ChecksState::Pending
    } else if page.values.is_empty() {
        ChecksState::NoneReported
    } else if page
        .values
        .iter()
        .all(|status| status.state == "SUCCESSFUL")
    {
        ChecksState::Passed
    } else {
        ChecksState::Unavailable
    }
}

fn get<T: serde::de::DeserializeOwned>(agent: &ureq::Agent, url: &Url) -> io::Result<T> {
    let mut response = agent
        .get(url.as_str())
        .header("Accept", "application/json")
        .header("User-Agent", "Arc-Desktop-Preview")
        .call()
        .map_err(|error| {
            io::Error::other(match error {
                ureq::Error::StatusCode(401 | 403 | 404) => {
                    "Bitbucket data is unavailable to public requests"
                }
                ureq::Error::StatusCode(429) => "Bitbucket rate limited the request",
                _ => "Could not read Bitbucket review data",
            })
        })?;
    if !response.status().is_success() {
        return Err(io::Error::other(
            "Bitbucket returned an unexpected response",
        ));
    }
    response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_json()
        .map_err(|_| {
            io::Error::other("Bitbucket review data was invalid or exceeded the response limit")
        })
}

#[derive(Deserialize)]
struct Page<T> {
    values: Vec<T>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct Pull {
    id: u64,
    title: String,
    state: String,
    draft: bool,
    source: Source,
}

#[derive(Deserialize)]
struct Source {
    branch: Branch,
    repository: Option<Repository>,
    commit: Option<Commit>,
}

#[derive(Deserialize)]
struct Branch {
    name: String,
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

#[derive(Deserialize)]
struct Commit {
    hash: Option<String>,
}

#[derive(Deserialize)]
struct Details {
    participants: Option<Vec<Participant>>,
}

#[derive(Deserialize)]
struct Participant {
    approved: bool,
    state: Option<String>,
}

#[derive(Deserialize)]
struct Status {
    state: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_success_only_with_complete_statuses() {
        let partial = serde_json::from_str(
            r#"{"next":"https://api.bitbucket.org/next","values":[{"state":"SUCCESSFUL"}]}"#,
        )
        .unwrap();
        assert_eq!(check_state(partial), ChecksState::Unavailable);

        let complete = serde_json::from_str(r#"{"values":[{"state":"SUCCESSFUL"}]}"#).unwrap();
        assert_eq!(check_state(complete), ChecksState::Passed);
    }

    #[test]
    fn requested_changes_take_precedence_over_approval() {
        let participants = [
            Participant {
                approved: true,
                state: None,
            },
            Participant {
                approved: false,
                state: Some("changes_requested".to_owned()),
            },
        ];
        assert_eq!(review_state(&participants), ReviewState::ChangesRequested);
    }
}
