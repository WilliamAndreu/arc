use crate::workspace::Workspace;
use arc_workspace::git::RepositoryStatus;
use arc_workspace::storage::SavedVerification;
use eframe::egui;
use std::path::{Path, PathBuf};

pub struct VerificationSnapshot {
    pub status: RepositoryStatus,
    pub latest: Option<SavedVerification>,
}

#[derive(Default)]
pub struct VerificationView {
    project: Option<PathBuf>,
    snapshot: Option<Result<VerificationSnapshot, String>>,
    summary: String,
    passed: Option<bool>,
    recording: bool,
    record_error: Option<String>,
}

impl VerificationView {
    pub fn refresh(&mut self, project: &Path, workspace: &Workspace) {
        if self.project.as_deref() != Some(project) {
            *self = Self {
                project: Some(project.to_path_buf()),
                ..Self::default()
            };
        }
        if !self.recording {
            self.snapshot = workspace
                .load_verification(project.to_path_buf())
                .err()
                .map(Err);
        }
    }

    pub fn loaded(&mut self, project: &Path, result: Result<VerificationSnapshot, String>) {
        if self.project.as_deref() == Some(project) {
            self.snapshot = Some(result);
        }
    }

    pub fn recorded(&mut self, project: &Path, result: Result<VerificationSnapshot, String>) {
        if self.project.as_deref() != Some(project) {
            return;
        }
        self.recording = false;
        match result {
            Ok(snapshot) => {
                self.summary.clear();
                self.passed = None;
                self.record_error = None;
                self.snapshot = Some(Ok(snapshot));
            }
            Err(error) => self.record_error = Some(error),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        project: Option<&Path>,
        unsaved: bool,
        workspace: &Workspace,
    ) {
        if let Some(project) = project.filter(|project| self.project.as_deref() != Some(project)) {
            self.refresh(project, workspace);
        }
        ui.horizontal_wrapped(|ui| {
            ui.heading("Verification");
            if let Some(project) = project {
                if ui
                    .add_enabled(!self.recording, egui::Button::new("Refresh"))
                    .clicked()
                {
                    self.refresh(project, workspace);
                }
            }
        });
        let Some(project) = project else {
            ui.label("Attach a Git repository to record a check.");
            return;
        };
        let snapshot = match &self.snapshot {
            None => {
                ui.label("Reading Git status and recorded checks…");
                return;
            }
            Some(Err(error)) => {
                ui.label(error);
                return;
            }
            Some(Ok(snapshot)) => snapshot,
        };
        if let Some(check) = &snapshot.latest {
            ui.strong("Latest recorded check");
            ui.label(&check.summary);
            ui.horizontal_wrapped(|ui| {
                ui.strong(if check.passed { "Passed" } else { "Failed" });
                ui.label(if !unsaved && check.is_current(&snapshot.status) {
                    "Current at last inspection"
                } else {
                    "Stale"
                });
            });
            ui.monospace(&check.revision);
        } else {
            ui.label("No checks recorded for this repository.");
        }
        ui.separator();

        let Some(commit) = snapshot
            .status
            .head
            .as_deref()
            .filter(|_| !snapshot.status.dirty && !unsaved)
        else {
            ui.label("Record a check from a clean Git commit.");
            return;
        };
        ui.strong("Record a local check");
        ui.label("Only record a result you verified on this commit.");
        ui.monospace(commit);
        ui.add_enabled(
            !self.recording,
            egui::TextEdit::singleline(&mut self.summary)
                .desired_width(420.0)
                .hint_text("Check and result summary"),
        );
        ui.add_enabled_ui(!self.recording, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.passed, Some(true), "Passed");
                ui.radio_value(&mut self.passed, Some(false), "Failed");
            });
        });
        let enabled = !self.recording && self.passed.is_some() && !self.summary.trim().is_empty();
        if ui
            .add_enabled(enabled, egui::Button::new("Record check"))
            .clicked()
        {
            if let Some(passed) = self.passed {
                self.record_error = workspace
                    .record_verification(
                        project.to_path_buf(),
                        commit.to_owned(),
                        self.summary.trim().to_owned(),
                        passed,
                    )
                    .err();
                self.recording = self.record_error.is_none();
            }
        }
        if let Some(error) = &self.record_error {
            ui.label(error);
        }
    }
}
