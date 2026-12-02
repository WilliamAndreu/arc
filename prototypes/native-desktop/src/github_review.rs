use arc_workspace::git::RepositoryStatus;
use arc_workspace::integrations::review::{ChecksState, ReviewOverview, ReviewState, ReviewTarget};
use arc_workspace::integrations::GitHost;
use eframe::egui;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

type FetchResult = Result<ReviewOverview, String>;

#[derive(Clone, PartialEq, Eq)]
struct ReviewSelection {
    root: PathBuf,
    branch: String,
    upstream: Option<String>,
}

impl ReviewSelection {
    fn from_status(status: &RepositoryStatus) -> Option<Self> {
        Some(Self {
            root: status.root.clone(),
            branch: status.branch.clone()?,
            upstream: status.upstream.clone(),
        })
    }

    fn matches(&self, status: &RepositoryStatus) -> bool {
        self.root == status.root
            && status.branch.as_deref() == Some(&self.branch)
            && self.upstream == status.upstream
    }
}
const MAX_CACHED_REPOSITORIES: usize = 16;

#[derive(Default)]
pub struct RemoteReview {
    pending: Option<(ReviewSelection, Receiver<FetchResult>)>,
    cached: VecDeque<(ReviewSelection, ReviewOverview)>,
    error: Option<(ReviewSelection, String)>,
}

impl RemoteReview {
    fn refresh(&mut self, context: &egui::Context, selection: ReviewSelection) {
        let requested = selection.clone();
        let context = context.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        self.error = None;
        match std::thread::Builder::new()
            .name("remote-review".to_owned())
            .spawn(move || {
                let result = arc_workspace::git::inspect_exact(&requested.root)
                    .and_then(|status| {
                        if !requested.matches(&status) {
                            return Err(std::io::Error::other(
                                "The selected branch changed. Refresh Git status and try again.",
                            ));
                        }
                        ReviewTarget::from_status(&status)
                    })
                    .and_then(ReviewTarget::fetch)
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
                context.request_repaint();
            }) {
            Ok(_) => self.pending = Some((selection.clone(), receiver)),
            Err(_) => {
                self.error = Some((selection, "Could not start the review request.".to_owned()))
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        root: Option<&Path>,
        status: Option<&RepositoryStatus>,
    ) {
        if let Some((selection, receiver)) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    let selection = selection.clone();
                    self.pending = None;
                    match result {
                        Ok(overview) => {
                            self.cached.retain(|(cached, _)| *cached != selection);
                            self.cached.push_front((selection, overview));
                            self.cached.truncate(MAX_CACHED_REPOSITORIES);
                        }
                        Err(error) => self.error = Some((selection, error)),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error =
                        Some((selection.clone(), "Remote refresh interrupted.".to_owned()));
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        ui.heading("Remote review");
        let Some(root) = root else {
            ui.label("Trust a local Git repository to look up its review.");
            return;
        };
        let Some(status) = status.filter(|status| status.root == root) else {
            ui.label("Refresh Git status to look up this repository’s review.");
            return;
        };
        let Some(selection) = ReviewSelection::from_status(status) else {
            ui.label("Check out a branch to look up its remote review.");
            return;
        };
        ui.label(
            "Look up the selected branch in its public GitHub, GitLab, or Bitbucket repository.",
        );
        if ui
            .add_enabled(
                self.pending.is_none(),
                egui::Button::new("Refresh remote review"),
            )
            .clicked()
        {
            self.refresh(ui.ctx(), selection.clone());
        }
        if self.pending.is_some() {
            ui.label("Reading remote review…");
        }
        let error = self
            .error
            .as_ref()
            .filter(|(current, _)| *current == selection);
        if let Some((_, error)) = error {
            ui.label(error);
        }
        let Some((_, overview)) = self
            .cached
            .iter()
            .find(|(current, _)| *current == selection)
        else {
            return;
        };

        ui.add_space(8.0);
        ui.separator();
        let provider = match overview.target.provider {
            GitHost::GitHub => "GitHub",
            GitHost::GitLab => "GitLab",
            GitHost::Bitbucket => "Bitbucket",
        };
        ui.strong(format!(
            "{provider} · {}",
            overview.target.repository_name()
        ));
        ui.monospace(&overview.target.branch);
        let age = overview.fetched_at.elapsed().unwrap_or_default().as_secs();
        let age = if age < 60 {
            "less than a minute ago".to_owned()
        } else {
            format!("{} min ago", age / 60)
        };
        let freshness = if error.is_some() {
            "Cached from"
        } else {
            "Fetched"
        };
        ui.label(format!("{freshness} {age}"));
        ui.ctx().request_repaint_after(Duration::from_secs(60));
        if let Some(review) = &overview.review {
            ui.hyperlink_to(
                format!("#{} {}", review.number, review.title),
                review.url.as_str(),
            );
            ui.label(match review.state {
                Some(ReviewState::Draft) => "Draft review",
                Some(ReviewState::AwaitingReview) => "Awaiting review",
                Some(ReviewState::Approved) => "Approval recorded",
                Some(ReviewState::ChangesRequested) => "Changes requested",
                None => "Review state unavailable",
            });
            ui.label(match review.checks {
                ChecksState::NoneReported => "No check runs reported",
                ChecksState::Pending => "CI in progress",
                ChecksState::Passed => "CI passed",
                ChecksState::Complete => "CI complete",
                ChecksState::Failed => "CI needs attention",
                ChecksState::Unavailable => "CI status unavailable",
            });
            if let Some(revision) = &review.head_revision {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Review head");
                    ui.monospace(&revision[..12]).on_hover_text(revision);
                });
            }
        } else {
            ui.label("No open review found for this branch.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_review_matches_its_local_branch_and_upstream() {
        let mut status = RepositoryStatus {
            root: PathBuf::from("repo"),
            head: None,
            branch: Some("topic".to_owned()),
            upstream: Some("origin/remote-topic".to_owned()),
            dirty: false,
        };
        let selection = ReviewSelection::from_status(&status).unwrap();

        status.dirty = true;
        assert!(selection.matches(&status));
        status.branch = Some("other-topic".to_owned());
        assert!(!selection.matches(&status));
        status.branch = Some("topic".to_owned());
        status.upstream = Some("fork/remote-topic".to_owned());
        assert!(!selection.matches(&status));
        status.branch = None;
        assert!(ReviewSelection::from_status(&status).is_none());
    }
}
