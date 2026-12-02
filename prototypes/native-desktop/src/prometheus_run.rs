use crate::prometheus_preflight::read_specification;
use arc_workspace::prometheus::{PreparedRun, RunExecution, RunStatus, RunSummary};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub struct RunControls {
    profile: String,
    login: crate::prometheus_login::CodexLogin,
    acceptance: String,
    active: Option<ActiveRun>,
    result: Option<Result<Option<Arc<RunSummary>>, String>>,
}

struct ActiveRun {
    cancel: Option<Sender<()>>,
    result: Receiver<Result<Option<Arc<RunSummary>>, String>>,
}

pub struct RunInputs<'a> {
    pub engine: &'a str,
    pub specification: &'a str,
    pub project: &'a std::path::Path,
    pub commit: &'a str,
    pub digest: &'a str,
}

impl RunControls {
    pub fn busy(&self) -> bool {
        self.active.is_some()
    }

    fn update(&mut self) {
        if let Some(active) = &self.active {
            self.result = match active.result.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Disconnected) => {
                    Some(Err("The run worker stopped unexpectedly.".to_owned()))
                }
                Err(TryRecvError::Empty) => None,
            };
            if self.result.is_some() {
                self.active = None;
            }
        }
    }

    pub fn cancel_for_close(&mut self) -> bool {
        self.update();
        if self.login.cancel_for_close() {
            return true;
        }
        if let Some(active) = &mut self.active {
            if let Some(sender) = active.cancel.take() {
                let _ = sender.send(());
            }
            return true;
        }
        false
    }

    pub fn show_status(&mut self, ui: &mut egui::Ui) -> Option<Arc<RunSummary>> {
        self.update();
        if let Some(active) = &mut self.active {
            ui.horizontal_wrapped(|ui| {
                ui.label(if active.cancel.is_some() {
                    "Preparing or running Prometheus…"
                } else {
                    "Cancelling…"
                });
                if ui
                    .add_enabled(active.cancel.is_some(), egui::Button::new("Cancel run"))
                    .clicked()
                {
                    if let Some(sender) = active.cancel.take() {
                        let _ = sender.send(());
                    }
                }
            });
        } else if let Some(result) = &self.result {
            match result {
                Ok(Some(report)) => {
                    let status = match report.status {
                        RunStatus::CandidateReviewed => "Candidate reviewed",
                        RunStatus::Verified => "Verified",
                        RunStatus::Blocked => "Run blocked",
                    };
                    let count = report.tasks.len();
                    let noun = if count == 1 { "task" } else { "tasks" };
                    ui.label(format!("{status} · {count} {noun}"));
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Run base commit");
                        ui.monospace(&report.base_commit);
                    });
                    if ui.button("View run report").clicked() {
                        return Some(Arc::clone(report));
                    }
                }
                Ok(None) => {
                    ui.label("Run cancelled.");
                }
                Err(message) => {
                    ui.label(message);
                }
            }
        }
        None
    }

    pub fn show_start(&mut self, ui: &mut egui::Ui, input: RunInputs<'_>) {
        ui.separator();
        if let Some(profile) = self.login.show(ui, input.project) {
            self.profile = profile;
        }
        let label = ui.label("Dedicated Codex profile");
        ui.add(
            egui::TextEdit::singleline(&mut self.profile)
                .hint_text("Absolute path to the dedicated Codex profile")
                .desired_width(420.0),
        )
        .labelled_by(label.id);
        let manifest = ui.label("Acceptance manifest (optional)");
        ui.add(
            egui::TextEdit::singleline(&mut self.acceptance)
                .hint_text("Absolute path to the acceptance JSON file")
                .desired_width(420.0),
        )
        .labelled_by(manifest.id);
        ui.horizontal_wrapped(|ui| {
            ui.label("Commit to run");
            ui.monospace(input.commit);
        });
        let profile = PathBuf::from(self.profile.trim());
        let acceptance = self.acceptance.trim();
        let acceptance_path = (!acceptance.is_empty()).then(|| PathBuf::from(acceptance));
        if ui
            .add_enabled(
                profile.is_absolute()
                    && !self.login.busy()
                    && acceptance_path
                        .as_ref()
                        .is_none_or(|path| path.is_absolute()),
                egui::Button::new("Start candidate run"),
            )
            .clicked()
        {
            let engine = PathBuf::from(input.engine.trim());
            let specification = PathBuf::from(input.specification.trim());
            let project = input.project.to_owned();
            let commit = input.commit.to_owned();
            let digest = input.digest.to_owned();
            let context = ui.ctx().clone();
            let (cancel, cancelled) = mpsc::channel();
            let (sender, result) = mpsc::sync_channel(1);
            let worker = std::thread::Builder::new()
                .name("prometheus-run".to_owned())
                .spawn(move || {
                    let run = || -> Result<Option<Arc<RunSummary>>, String> {
                        let source = read_specification(&specification)?;
                        let prepared =
                            PreparedRun::prepare(&engine, &project, &commit, &digest, &source)
                                .map_err(|error| error.to_string())?;
                        if !matches!(cancelled.try_recv(), Err(TryRecvError::Empty)) {
                            return Ok(None);
                        }
                        let acceptance = acceptance_path
                            .as_deref()
                            .map(read_specification)
                            .transpose()?;
                        let mut running = RunExecution::start_with_acceptance(
                            prepared,
                            &profile,
                            acceptance.as_deref(),
                        )
                        .map_err(|error| error.to_string())?;
                        loop {
                            if !matches!(cancelled.try_recv(), Err(TryRecvError::Empty)) {
                                running.cancel().map_err(|error| error.to_string())?;
                                return Ok(None);
                            }
                            if let Some(report) =
                                running.poll().map_err(|error| error.to_string())?
                            {
                                return Ok(Some(Arc::new(report)));
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    };
                    let _ = sender.send(run());
                    context.request_repaint();
                });
            self.result = None;
            if worker.is_ok() {
                self.active = Some(ActiveRun {
                    cancel: Some(cancel),
                    result,
                });
            } else {
                self.result = Some(Err("Could not start the run worker.".to_owned()));
            }
        }
    }
}
