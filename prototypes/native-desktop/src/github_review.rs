use arc_workspace::integrations::review::{ChecksState, ReviewOverview, ReviewState, ReviewTarget};
use arc_workspace::integrations::GitHost;
use eframe::egui;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

type FetchResult = (PathBuf, Result<ReviewOverview, String>);
const MAX_CACHED_REPOSITORIES: usize = 16;

#[derive(Default)]
pub struct RemoteReview {
    pending: Option<Receiver<FetchResult>>,
    cached: VecDeque<(PathBuf, ReviewOverview)>,
    error: Option<(PathBuf, String)>,
}

impl RemoteReview {
    fn refresh(&mut self, context: &egui::Context, root: &Path) {
        let project = root.to_path_buf();
        let context = context.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        self.error = None;
        match std::thread::Builder::new()
            .name("remote-review".to_owned())
            .spawn(move || {
                let result = ReviewTarget::from_repository(&project)
                    .and_then(ReviewTarget::fetch)
                    .map_err(|error| error.to_string());
                let _ = sender.send((project, result));
                context.request_repaint();
            }) {
            Ok(_) => self.pending = Some(receiver),
            Err(_) => {
                self.error = Some((
                    root.to_path_buf(),
                    "Could not start the review request.".to_owned(),
                ))
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, root: Option<&Path>) {
        if let Some(result) = self.pending.as_ref().map(Receiver::try_recv) {
            match result {
                Ok((path, result)) => {
                    self.pending = None;
                    match result {
                        Ok(overview) => {
                            self.cached.retain(|(cached_path, _)| *cached_path != path);
                            self.cached.push_front((path, overview));
                            self.cached.truncate(MAX_CACHED_REPOSITORIES);
                        }
                        Err(error) => self.error = Some((path, error)),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    if let Some(root) = root {
                        self.error =
                            Some((root.to_path_buf(), "Remote refresh interrupted.".to_owned()));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        ui.heading("Remote review");
        let Some(root) = root else {
            ui.label("Attach a local Git repository to look up its review.");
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
            self.refresh(ui.ctx(), root);
        }
        if self.pending.is_some() {
            ui.label("Reading remote review…");
        }
        let error = self.error.as_ref().filter(|(path, _)| path == root);
        if let Some((_, error)) = error {
            ui.label(error);
        }
        let Some((_, overview)) = self.cached.iter().find(|(path, _)| path == root) else {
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
