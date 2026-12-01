use super::review::{ChecksState, ReviewOverview, ReviewState, ReviewSummary, ReviewTarget};
use crate::git;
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
    let endpoint = api_url(&target);
    let mut list_url = endpoint.clone();
    list_url.query_pairs_mut().extend_pairs([
        ("state", "opened"),
        ("scope", "all"),
        ("source_branch", target.branch.as_str()),
        ("order_by", "updated_at"),
        ("sort", "desc"),
        ("per_page", "20"),
    ]);
    let merges: Vec<Merge> = get(&agent, &list_url)?;
    let possibly_more = merges.len() == 20;
    // A GitLab project can receive merge requests from forks with the same branch name.
    let matched = merges.into_iter().find(|merge| {
        merge.source_project_id == Some(merge.target_project_id)
            && merge.source_branch == target.branch
    });
    if matched.is_none() && possibly_more {
        return Err(io::Error::other(
            "GitLab returned too many merge requests for this branch",
        ));
    }
    let review = matched.map(|merge| summarize(&agent, &target, endpoint, merge));
    Ok(ReviewOverview {
        target,
        review,
        fetched_at: SystemTime::now(),
    })
}

fn api_url(target: &ReviewTarget) -> Url {
    let mut url = Url::parse("https://gitlab.com/").expect("fixed GitLab origin");
    url.path_segments_mut().expect("GitLab API paths").extend([
        "api",
        "v4",
        "projects",
        target.repository_name(),
        "merge_requests",
    ]);
    url
}

fn summarize(
    agent: &ureq::Agent,
    target: &ReviewTarget,
    mut url: Url,
    merge: Merge,
) -> ReviewSummary {
    let number = merge.iid.to_string();
    url.path_segments_mut()
        .expect("GitLab API paths")
        .push(&number);
    let details = get::<Details>(agent, &url).ok();
    let state = if merge.draft {
        Some(ReviewState::Draft)
    } else if details
        .as_ref()
        .and_then(|d| d.detailed_merge_status.as_deref())
        == Some("requested_changes")
    {
        Some(ReviewState::ChangesRequested)
    } else {
        url.path_segments_mut()
            .expect("GitLab API paths")
            .push("approvals");
        get::<Approvals>(agent, &url).ok().map(|approval| {
            if approval.approved_by.is_empty() || approval.approvals_left > 0 {
                ReviewState::AwaitingReview
            } else {
                ReviewState::Approved
            }
        })
    };
    let checks = details
        .and_then(|details| details.head_pipeline)
        .filter(|pipeline| pipeline.sha == merge.sha)
        .map_or(ChecksState::Unavailable, |pipeline| {
            pipeline_state(&pipeline.status)
        });
    let url = Url::parse(&format!(
        "https://gitlab.com/{}/-/merge_requests/{number}",
        target.repository_name()
    ))
    .expect("validated GitLab path and numeric merge request");
    ReviewSummary {
        number: merge.iid,
        title: merge.title,
        url,
        state,
        checks,
        head_revision: git::is_object_id(merge.sha.as_bytes()).then_some(merge.sha),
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
                    "GitLab data is unavailable to public requests"
                }
                ureq::Error::StatusCode(429) => "GitLab rate limited the request",
                _ => "Could not read GitLab review data",
            })
        })?;
    if !response.status().is_success() {
        return Err(io::Error::other("GitLab returned an unexpected response"));
    }
    response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_json()
        .map_err(|_| {
            io::Error::other("GitLab review data was invalid or exceeded the response limit")
        })
}

fn pipeline_state(state: &str) -> ChecksState {
    match state {
        "success" => ChecksState::Passed,
        "created" | "running" | "pending" | "preparing" | "waiting_for_resource" | "scheduled" => {
            ChecksState::Pending
        }
        "failed" | "canceled" | "manual" => ChecksState::Failed,
        "skipped" => ChecksState::Complete,
        _ => ChecksState::Unavailable,
    }
}

#[derive(Deserialize)]
struct Merge {
    iid: u64,
    title: String,
    sha: String,
    draft: bool,
    source_branch: String,
    source_project_id: Option<u64>,
    target_project_id: u64,
}

#[derive(Deserialize)]
struct Details {
    detailed_merge_status: Option<String>,
    head_pipeline: Option<Pipeline>,
}

#[derive(Deserialize)]
struct Pipeline {
    sha: String,
    status: String,
}

#[derive(Deserialize)]
struct Approvals {
    approvals_left: u64,
    approved_by: Vec<serde::de::IgnoredAny>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_nested_namespace_as_one_project_segment() {
        let target = ReviewTarget::from_remote(
            "git@gitlab.com:group/subgroup/project.git",
            "topic".to_owned(),
        )
        .unwrap();
        assert_eq!(
            api_url(&target).as_str(),
            "https://gitlab.com/api/v4/projects/group%2Fsubgroup%2Fproject/merge_requests"
        );
        assert_eq!(pipeline_state("running"), ChecksState::Pending);
        assert_eq!(pipeline_state("manual"), ChecksState::Failed);
        assert_eq!(pipeline_state("future_status"), ChecksState::Unavailable);
    }
}
