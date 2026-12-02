use arc_workspace::prometheus::{validate_specification, RunSummary, ValidatedSpecification};
use eframe::egui;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

type ValidationResult = Result<ValidatedSpecification, String>;
const MAX_SPECIFICATION_BYTES: u64 = 256 * 1024;

#[derive(Default)]
pub struct PrometheusPreflight {
    engine: String,
    #[cfg(target_os = "linux")]
    run: crate::prometheus_run::RunControls,
    specification: String,
    pending: Option<(PathBuf, Receiver<ValidationResult>)>,
    result: Option<(PathBuf, ValidationResult)>,
}

impl PrometheusPreflight {
    #[cfg(target_os = "linux")]
    pub fn cancel_for_close(&mut self) -> bool {
        self.run.cancel_for_close()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        project: Option<&Path>,
        _commit: Option<&str>,
    ) -> Option<Arc<RunSummary>> {
        #[cfg(target_os = "linux")]
        if let Some(report) = self.run.show_status(ui) {
            return Some(report);
        }
        if let Some((origin, receiver)) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    self.result = Some((origin.clone(), result));
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.result = Some((
                        origin.clone(),
                        Err("Validation stopped unexpectedly. Try again.".to_owned()),
                    ));
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => (),
            }
        }

        ui.heading("Validate specification");
        let Some(project) = project else {
            ui.label("Attach a Git repository to validate a specification for it.");
            return None;
        };
        let validating = self.pending.is_some();
        let idle = !validating;
        #[cfg(target_os = "linux")]
        let idle = idle && !self.run.busy();
        let mut changed = false;
        ui.add_enabled_ui(idle, |ui| {
            let engine = ui.label("Engine checkout");
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut self.engine)
                        .hint_text("Absolute path to the Prometheus Git checkout")
                        .desired_width(420.0),
                )
                .labelled_by(engine.id)
                .changed();

            let specification = ui.label("Specification file");
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut self.specification)
                        .hint_text("Absolute path to the JSON specification")
                        .desired_width(420.0),
                )
                .labelled_by(specification.id)
                .changed();
        });
        if changed {
            self.result = None;
        }
        let ready = idle && !self.engine.trim().is_empty() && !self.specification.trim().is_empty();
        if ui
            .add_enabled(ready, egui::Button::new("Validate"))
            .clicked()
        {
            self.start(ui.ctx(), project);
        }
        if validating {
            ui.label("Validating specification…");
        } else if let Some((_, result)) = self.result.as_ref().filter(|(root, _)| root == project) {
            match result {
                Ok(specification) => {
                    show_result(ui, specification);
                    #[cfg(target_os = "linux")]
                    if idle {
                        if let Some(commit) = _commit {
                            self.run.show_start(
                                ui,
                                crate::prometheus_run::RunInputs {
                                    engine: &self.engine,
                                    specification: &self.specification,
                                    project,
                                    commit,
                                    digest: &specification.spec_sha256,
                                },
                            );
                        } else {
                            ui.label("Refresh Git to select a commit for this run.");
                        }
                    }
                }
                Err(message) => {
                    ui.label(message);
                }
            }
        }
        None
    }

    fn start(&mut self, context: &egui::Context, project: &Path) {
        self.result = None;
        let engine = PathBuf::from(self.engine.trim());
        let specification = PathBuf::from(self.specification.trim());
        if !engine.is_absolute() || !specification.is_absolute() {
            self.result = Some((
                project.to_path_buf(),
                Err("Enter absolute paths for both fields.".to_owned()),
            ));
            return;
        }

        let root = project.to_path_buf();
        let context = context.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("prometheus-preflight".to_owned())
            .spawn(move || {
                let _ = sender.send(read_and_validate(&engine, &root, &specification));
                context.request_repaint();
            });
        if worker.is_ok() {
            self.pending = Some((project.to_path_buf(), receiver));
        } else {
            self.result = Some((
                project.to_path_buf(),
                Err("Could not start validation. Try again.".to_owned()),
            ));
        }
    }
}

fn read_and_validate(engine: &Path, project: &Path, path: &Path) -> ValidationResult {
    let specification = read_specification(path)?;
    validate_specification(engine, project, &specification).map_err(|error| error.to_string())
}

pub(crate) fn read_specification(path: &Path) -> Result<String, String> {
    let metadata = path.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_SPECIFICATION_BYTES {
        return Err("Choose a regular JSON specification file up to 256 KiB.".to_owned());
    }
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut specification = String::new();
    file.take(MAX_SPECIFICATION_BYTES + 1)
        .read_to_string(&mut specification)
        .map_err(|error| error.to_string())?;
    Ok(specification)
}

fn show_result(ui: &mut egui::Ui, specification: &ValidatedSpecification) {
    ui.add_space(12.0);
    ui.strong("Specification valid");
    ui.horizontal_wrapped(|ui| {
        ui.label("SHA-256");
        ui.monospace(
            specification
                .spec_sha256
                .get(..12)
                .unwrap_or(&specification.spec_sha256),
        )
        .on_hover_text(&specification.spec_sha256);
        if ui.small_button("Copy SHA-256").clicked() {
            ui.ctx().copy_text(specification.spec_sha256.clone());
        }
    });
    ui.add_space(8.0);
    ui.strong("Task order");
    egui::ScrollArea::vertical().max_height(90.0).show_rows(
        ui,
        22.0,
        specification.task_order.len(),
        |ui, rows| {
            for index in rows {
                ui.add(
                    egui::Label::new(format!(
                        "{}. {}",
                        index + 1,
                        specification.task_order[index]
                    ))
                    .truncate(),
                );
            }
        },
    );
}
