//! Read-only issue metadata from an explicitly selected Jira Cloud site.

use serde::Deserialize;
use std::io;
use std::time::{Duration, SystemTime};
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueTarget {
    site: Url,
    key: String,
}

#[derive(Debug)]
pub struct IssueSnapshot {
    pub key: String,
    pub url: Url,
    pub summary: String,
    pub status: String,
    pub priority: Option<String>,
    pub assignee: Option<String>,
    pub updated: Option<String>,
    pub fetched_at: SystemTime,
}

impl IssueTarget {
    pub fn site(&self) -> &str {
        self.site.as_str()
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn new(site: &str, key: &str) -> io::Result<Self> {
        let invalid_site = || io::Error::other("Enter the HTTPS address of a Jira Cloud site");
        let site = Url::parse(site.trim()).map_err(|_| invalid_site())?;
        let tenant = site
            .host_str()
            .and_then(|host| host.strip_suffix(".atlassian.net"));
        if site.scheme() != "https"
            || !tenant.is_some_and(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
            || !site.username().is_empty()
            || site.password().is_some()
            || site.port().is_some()
            || site.path() != "/"
            || site.query().is_some()
            || site.fragment().is_some()
        {
            return Err(invalid_site());
        }
        let key = issue_key(key.trim())
            .ok_or_else(|| io::Error::other("Enter a Jira issue key such as TEAM-123"))?;
        Ok(Self { site, key })
    }

    fn endpoint(&self) -> Url {
        let mut endpoint = self.site.clone();
        endpoint
            .path_segments_mut()
            .expect("Jira HTTPS endpoint")
            .extend(["rest", "api", "3", "issue", &self.key]);
        endpoint
            .query_pairs_mut()
            .append_pair("fields", "summary,status,priority,assignee,updated");
        endpoint
    }

    pub fn fetch(self) -> io::Result<IssueSnapshot> {
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder()
                .https_only(true)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(5)))
                .build(),
        );
        let mut response = agent
            .get(self.endpoint().as_str())
            .header("Accept", "application/json")
            .call()
            .map_err(|error| {
                io::Error::other(match error {
                    ureq::Error::StatusCode(401 | 403 | 404) => {
                        "Jira could not find the issue or it requires access"
                    }
                    ureq::Error::StatusCode(429) => "Jira rate limited the request",
                    _ => "Could not read the Jira issue",
                })
            })?;
        if !response.status().is_success() {
            return Err(io::Error::other("Jira returned an unexpected response"));
        }
        let issue = response
            .body_mut()
            .with_config()
            .limit(512 * 1024)
            .read_json()
            .map_err(|_| {
                io::Error::other("Jira issue data was invalid or exceeded the response limit")
            })?;
        self.snapshot(issue)
    }

    fn snapshot(&self, issue: Issue) -> io::Result<IssueSnapshot> {
        let key = issue_key(&issue.key)
            .ok_or_else(|| io::Error::other("Jira returned an invalid issue key"))?;
        let mut url = self.site.clone();
        url.path_segments_mut()
            .expect("Jira HTTPS endpoint")
            .extend(["browse", &key]);
        Ok(IssueSnapshot {
            key,
            url,
            summary: issue.fields.summary,
            status: issue.fields.status.name,
            priority: issue.fields.priority.map(|priority| priority.name),
            assignee: issue.fields.assignee.map(|assignee| assignee.display_name),
            updated: issue.fields.updated,
            fetched_at: SystemTime::now(),
        })
    }
}

fn issue_key(key: &str) -> Option<String> {
    let (project, number) = key.split_once('-')?;
    if key.len() > 64
        || !project.as_bytes().first()?.is_ascii_alphabetic()
        || !project.bytes().all(|byte| byte.is_ascii_alphanumeric())
        || number.is_empty()
        || number.starts_with('0')
        || !number.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some(key.to_ascii_uppercase())
}

#[derive(Deserialize)]
struct Issue {
    key: String,
    fields: Fields,
}
#[derive(Deserialize)]
struct Fields {
    summary: String,
    status: Named,
    priority: Option<Named>,
    assignee: Option<Assignee>,
    updated: Option<String>,
}
#[derive(Deserialize)]
struct Named {
    name: String,
}
#[derive(Deserialize)]
struct Assignee {
    #[serde(rename = "displayName")]
    display_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_an_explicit_cloud_site_and_issue_key() {
        let target = IssueTarget::new("https://team.atlassian.net", "team-123").unwrap();
        assert_eq!(target.endpoint().path(), "/rest/api/3/issue/TEAM-123");
        for site in [
            "http://team.atlassian.net",
            "https://team.atlassian.net.example.org",
            "https://anything@team.atlassian.net",
            "https://team.atlassian.net/other",
            "https://team.atlassian.net:3000",
            "https://127.0.0.1",
        ] {
            assert!(IssueTarget::new(site, "TEAM-1").is_err());
        }
        assert!(IssueTarget::new("https://team.atlassian.net", "../TEAM-1").is_err());
    }

    #[test]
    fn decodes_metadata_and_builds_the_deep_link_from_the_selected_site() {
        let target = IssueTarget::new("https://team.atlassian.net/", "team-1").unwrap();
        let issue = serde_json::from_str(r#"{"key":"TEAM-2","fields":{"summary":"Prepare release","status":{"name":"Open"},"assignee":{"displayName":"Alex"},"priority":null,"updated":"2026-01-01"}}"#).unwrap();
        let result = target.snapshot(issue).unwrap();
        assert_eq!(
            result.url.as_str(),
            "https://team.atlassian.net/browse/TEAM-2"
        );
        assert_eq!(result.assignee.as_deref(), Some("Alex"));
        assert_eq!(result.status, "Open");
        assert!(result.priority.is_none());
    }
}
