use super::{repository_link, GitHost};
use crate::git;
use std::{io, path::Path, time::SystemTime};
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewTarget {
    pub(crate) repository: String,
    pub provider: GitHost,
    pub branch: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReviewState {
    Draft,
    AwaitingReview,
    Approved,
    ChangesRequested,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ChecksState {
    NoneReported,
    Pending,
    Passed,
    Complete,
    Failed,
    Unavailable,
}

#[derive(Debug)]
pub struct ReviewSummary {
    pub number: u64,
    pub title: String,
    pub url: Url,
    pub state: Option<ReviewState>,
    pub checks: ChecksState,
    pub head_revision: Option<String>,
}

#[derive(Debug)]
pub struct ReviewOverview {
    pub target: ReviewTarget,
    pub review: Option<ReviewSummary>,
    pub fetched_at: SystemTime,
}

impl ReviewTarget {
    pub fn from_repository(root: &Path) -> io::Result<Self> {
        Self::from_status(&git::inspect(root)?)
    }

    pub fn from_status(status: &git::RepositoryStatus) -> io::Result<Self> {
        let branch = status
            .branch
            .clone()
            .ok_or_else(|| io::Error::other("Check out a branch to look up its remote review"))?;
        let reference = format!("refs/heads/{branch}");
        let upstream = git::git_at_root(
            &status.root,
            &[
                "for-each-ref",
                "--format=%(upstream:remotename)%00%(upstream:remoteref)",
                &reference,
            ],
        )?;
        let (remote, remote_branch) = upstream
            .trim_end_matches(['\r', '\n'])
            .split_once('\0')
            .unwrap_or_default();
        let (remote, branch) = if remote.is_empty() {
            ("origin", branch)
        } else {
            let branch = remote_branch
                .strip_prefix("refs/heads/")
                .filter(|branch| !branch.is_empty())
                .ok_or_else(|| io::Error::other("The branch upstream is not a remote branch"))?;
            (remote, branch.to_owned())
        };
        let address = git::git_at_root(&status.root, &["remote", "get-url", "--", remote])
            .map_err(|_| io::Error::other("Could not read the branch's Git remote"))?;
        Self::from_remote(address.trim_end_matches(['\r', '\n']), branch).ok_or_else(|| {
            io::Error::other(
                "Choose a branch linked to a public GitHub, GitLab, or Bitbucket repository",
            )
        })
    }

    pub(crate) fn from_remote(remote: &str, branch: String) -> Option<Self> {
        let link = repository_link(remote, &[])?;
        if link.port.is_some()
            || !link.path.split('/').all(|segment| {
                !matches!(segment, "" | "." | "..")
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
            })
        {
            return None;
        }
        Some(Self {
            repository: link.path,
            provider: link.provider,
            branch,
        })
    }

    pub fn repository_name(&self) -> &str {
        &self.repository
    }

    pub fn fetch(self) -> io::Result<ReviewOverview> {
        match self.provider {
            GitHost::GitHub => super::github::fetch(self),
            GitHost::GitLab => super::gitlab::fetch(self),
            GitHost::Bitbucket => super::bitbucket::fetch(self),
        }
    }
}
