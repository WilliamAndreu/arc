//! Local inference of repository and work-item links.

mod bitbucket;
mod github;
mod gitlab;
pub mod jira;
pub mod review;

use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHost {
    GitHub,
    GitLab,
    Bitbucket,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RepositoryLink {
    pub provider: GitHost,
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
}

/// Extract a host and repository path without retaining credentials or query values.
pub fn repository_link(
    remote: &str,
    configured_hosts: &[(&str, Option<u16>, GitHost)],
) -> Option<RepositoryLink> {
    let parsed = if remote.contains("://") {
        Url::parse(remote).ok()?
    } else {
        let (ssh, path) = remote.split_once(':')?;
        let (_, host) = ssh.rsplit_once('@')?;
        if host.contains('/') || path.starts_with('/') {
            return None;
        }
        Url::parse(&format!("ssh://{host}/{path}")).ok()?
    };
    if !matches!(parsed.scheme(), "https" | "http" | "ssh" | "git") {
        return None;
    }
    let host = parsed.host_str()?;
    let port = parsed.port();
    let configured = configured_hosts
        .iter()
        .find_map(|(name, configured_port, provider)| {
            (name.eq_ignore_ascii_case(host) && *configured_port == port).then_some(*provider)
        });
    let provider = configured.or_else(|| {
        if port.is_some() {
            return None;
        }
        match host {
            "github.com" => Some(GitHost::GitHub),
            "gitlab.com" => Some(GitHost::GitLab),
            "bitbucket.org" => Some(GitHost::Bitbucket),
            _ => None,
        }
    })?;
    let path = parsed.path().trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut segments = path.split('/');
    let namespace = segments.next()?;
    let repository = segments.next()?;
    if namespace.is_empty()
        || repository.is_empty()
        || segments.clone().any(str::is_empty)
        || path.contains('%')
        || (provider != GitHost::GitLab && segments.next().is_some())
    {
        return None;
    }
    Some(RepositoryLink {
        provider,
        host: host.to_owned(),
        port,
        path: path.to_owned(),
    })
}

/// Suggest an issue link only when exactly one key for the configured project is present.
pub fn jira_issue_key(branch: &str, project: &str) -> Option<String> {
    if project.is_empty()
        || !project.bytes().next()?.is_ascii_alphabetic()
        || !project.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return None;
    }
    let words: Vec<_> = branch
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-')
        .flat_map(|part| part.split('-'))
        .collect();
    let mut matches = words.windows(2).filter_map(|pair| {
        let number = pair[1];
        (pair[0].eq_ignore_ascii_case(project)
            && !number.starts_with('0')
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(number)
    });
    let first = matches.next()?;
    if matches.any(|number| number != first) {
        return None;
    }
    Some(format!("{}-{first}", project.to_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_known_git_hosts_and_drops_credentials() {
        for (remote, expected, path) in [
            (
                "https://name:password@github.com/org/repo.git?token=hidden",
                GitHost::GitHub,
                "org/repo",
            ),
            (
                "git@gitlab.com:org/team/repo.git",
                GitHost::GitLab,
                "org/team/repo",
            ),
            (
                "ssh://git@bitbucket.org/org/repo",
                GitHost::Bitbucket,
                "org/repo",
            ),
        ] {
            let link = repository_link(remote, &[]).unwrap();
            assert_eq!((link.provider, link.path.as_str()), (expected, path));
        }
    }

    #[test]
    fn requires_an_explicit_mapping_for_private_hosts() {
        let remote = "ssh://git@example.org:2222/org/team/repo.git";
        assert!(repository_link(remote, &[]).is_none());
        let link =
            repository_link(remote, &[("example.org", Some(2222), GitHost::GitLab)]).unwrap();
        assert_eq!((link.host.as_str(), link.port), ("example.org", Some(2222)));
        assert!(repository_link("C:/repo", &[]).is_none());
    }

    #[test]
    fn suggests_only_unambiguous_keys_for_the_selected_jira_project() {
        assert_eq!(
            jira_issue_key("feature/arc-123-file-review", "ARC").as_deref(),
            Some("ARC-123")
        );
        assert_eq!(jira_issue_key("fix/ARC-12-or-ARC-19", "ARC"), None);
        assert_eq!(jira_issue_key("fix/other-123", "ARC"), None);
        assert_eq!(jira_issue_key("fix/arc-0", "ARC"), None);
    }
}
