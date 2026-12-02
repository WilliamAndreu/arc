use crate::workspace::Workspace;
use arc_workspace::storage::SavedDecision;
use eframe::egui;
use std::path::Path;

#[derive(Default)]
pub struct Decisions {
    draft: String,
    items: Option<Result<Vec<SavedDecision>, String>>,
    saving: bool,
    save_error: Option<String>,
}

impl Decisions {
    pub(crate) fn items(&self) -> Option<Result<&[SavedDecision], &str>> {
        self.items
            .as_ref()
            .map(|items| items.as_deref().map_err(String::as_str))
    }

    pub fn loaded(&mut self, items: Result<Vec<SavedDecision>, String>) {
        self.items = Some(items);
    }

    pub fn saved(&mut self, result: Result<(), String>, workspace: &Workspace) {
        self.saving = false;
        match result {
            Ok(()) => {
                self.draft.clear();
                self.refresh(workspace);
            }
            Err(error) => self.save_error = Some(error),
        }
    }

    pub fn refresh(&mut self, workspace: &Workspace) {
        self.items = workspace.load_decisions().err().map(Err);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, source: Option<&Path>, workspace: &Workspace) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading("Work item decisions");
            if let Some(source) = source {
                ui.label(format!("Source repository · {}", source.display()));
                let draft_field = ui.add_enabled(
                    !self.saving,
                    egui::TextEdit::multiline(&mut self.draft)
                        .desired_rows(3)
                        .desired_width(500.0)
                        .hint_text("Record a confirmed decision"),
                );
                ui.ctx().accesskit_node_builder(draft_field.id, |node| {
                    node.set_label("Record a confirmed decision");
                });
                let draft = self.draft.trim();
                if ui
                    .add_enabled(
                        !self.saving && !draft.is_empty(),
                        egui::Button::new(if self.saving {
                            "Recording…"
                        } else {
                            "Record decision"
                        }),
                    )
                    .clicked()
                {
                    self.save_error = workspace
                        .record_decision(source.to_path_buf(), draft.to_owned())
                        .err();
                    self.saving = self.save_error.is_none();
                }
            } else {
                ui.label("Attach a Git repository to record a decision.");
            }
            if let Some(error) = &self.save_error {
                ui.label(error);
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.strong("Recent decisions");
                if ui.button("Refresh").clicked() {
                    self.refresh(workspace);
                }
            });
            ui.separator();
            match self.items() {
                None => {
                    ui.label("Loading decisions…");
                }
                Some(Err(error)) => {
                    ui.label(error);
                }
                Some(Ok([])) => {
                    ui.label("No decisions recorded.");
                }
                Some(Ok(items)) => {
                    for decision in items {
                        ui.push_id(decision.id, |ui| {
                            ui.label(&decision.text);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(format!("Source · {}", decision.source.display()));
                                if ui.button("Copy with source").clicked() {
                                    ui.ctx().copy_text(format!(
                                        "{}\nSource repository: {}",
                                        decision.text,
                                        decision.source.display(),
                                    ));
                                }
                            });
                            ui.separator();
                        });
                    }
                }
            }
        });
    }
}
