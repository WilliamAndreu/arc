use crate::document::Document;
use crate::file_tree::FileTree;
use crate::terminal::Terminal;
use crate::workspace::{ReviewBase, Workspace};
use crate::DiskComparison;
use arc_workspace::git::ChangedFile;
use eframe::egui;
use similar::ChangeTag;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub enum SessionAction {
    Start,
    Stop,
}

pub struct ProjectWindow {
    pub root: PathBuf,
    pub file_tree: Option<Result<Arc<FileTree>, String>>,
    pub changed_files: Option<Result<Arc<[ChangedFile]>, String>>,
    changes: bool,
    document: Option<Document>,
    close_requested: bool,
    close_focus: crate::DialogFocus,
    review_request: Option<u64>,
    revision: Option<String>,
    disk_comparison: Option<DiskComparison>,
    diff: Vec<(ChangeTag, String)>,
    background_diff: crate::line_diff::Background,
    pub message: Option<String>,
}

impl ProjectWindow {
    pub fn new(root: PathBuf, workspace: &Workspace, context: &egui::Context) -> Self {
        let file_tree = workspace.browse(root.clone()).err().map(Err);
        Self {
            root,
            file_tree,
            changed_files: None,
            changes: false,
            document: None,
            close_requested: false,
            close_focus: crate::DialogFocus::default(),
            review_request: None,
            revision: None,
            disk_comparison: None,
            diff: Vec::new(),
            background_diff: crate::line_diff::Background::new(context),
            message: None,
        }
    }

    pub fn viewport(&self) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(("arc-project", &self.root))
    }

    pub fn review_loaded(&mut self, id: u64, result: Result<ReviewBase, String>) {
        if self.review_request != Some(id) {
            return;
        }
        self.review_request = None;
        match result {
            Ok(base) => {
                self.revision = base.revision;
                if let Some(document) = &mut self.document {
                    document.original = base.text;
                }
                self.update_diff();
            }
            Err(error) => self.message = Some(error),
        }
    }

    pub fn dirty(&self) -> bool {
        self.document.as_ref().is_some_and(Document::dirty)
    }

    pub fn save(&mut self) -> Result<(), String> {
        if let Some(document) = self.document.as_mut().filter(|document| document.dirty()) {
            document.save().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub fn disk_loaded(&mut self, id: u64, result: Result<String, String>) {
        if matches!(self.disk_comparison, Some(DiskComparison::Loading(pending)) if id == pending) {
            self.disk_comparison = Some(match result {
                Ok(text) => DiskComparison::Ready(text),
                Err(error) => DiskComparison::Unavailable(error),
            });
            self.update_diff();
        }
    }

    fn show_disk_controls(&mut self, ui: &mut egui::Ui, workspace: &Workspace) {
        let Some(document) = &mut self.document else {
            return;
        };
        let mut refresh_diff = false;
        ui.horizontal_wrapped(|ui| {
            let label = if self.disk_comparison.is_some() {
                "Refresh disk"
            } else {
                "Compare with disk"
            };
            if ui
                .add_enabled(
                    !matches!(self.disk_comparison, Some(DiskComparison::Loading(_))),
                    egui::Button::new(label),
                )
                .clicked()
            {
                self.disk_comparison = Some(match workspace.compare_disk(document.path.clone()) {
                    Ok(id) => DiskComparison::Loading(id),
                    Err(error) => DiskComparison::Unavailable(error),
                });
                refresh_diff = true;
            }
            if self.disk_comparison.is_some() && ui.button("Return to review diff").clicked() {
                self.disk_comparison = None;
                refresh_diff = true;
            } else if let Some(DiskComparison::Ready(disk)) = &self.disk_comparison {
                if document.dirty()
                    && *disk != document.saved
                    && ui.button("Save over compared version").clicked()
                {
                    self.message = document
                        .save_over_snapshot(disk)
                        .err()
                        .map(|error| error.to_string());
                    if self.message.is_none() {
                        self.disk_comparison = None;
                        refresh_diff = true;
                    }
                }
            }
        });
        if refresh_diff {
            self.update_diff();
        }
    }

    fn update_diff(&mut self) {
        if let Some(document) = &self.document {
            let base = match &self.disk_comparison {
                Some(DiskComparison::Ready(text)) => text,
                _ => &document.original,
            };
            self.diff = self.background_diff.update(base, &document.text);
        }
    }

    fn confirm_close(&mut self, context: &egui::Context) -> bool {
        if !self.close_requested {
            self.close_focus.restore_when_closed(context);
            return false;
        }
        let title = "Unsaved project changes";
        let opening = self.close_focus.begin(context);
        let modal = egui::Modal::new(egui::Id::new("project-unsaved-close")).show(context, |ui| {
            crate::name_dialog(ui, title);
            ui.heading(title);
            ui.label("Save your changes before closing the project window?");
            if let Some(message) = &self.message {
                ui.label(message);
            }
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                if opening {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    self.close_requested = false;
                }
                if ui.button("Discard and close").clicked() {
                    return true;
                }
                if ui.button("Save and close").clicked() {
                    self.message = self.save().err();
                    return !self.dirty();
                }
                false
            })
            .inner
        });
        if modal.should_close() {
            self.close_requested = false;
        }
        if !self.close_requested {
            self.close_focus.restore(context);
        }
        modal.inner
    }

    fn open(&mut self, path: PathBuf, workspace: &Workspace) {
        if self.dirty() {
            self.message = Some("Save your changes before opening another file.".to_owned());
            return;
        }
        self.message = None;
        self.review_request = None;
        self.revision = None;
        self.disk_comparison = None;
        self.diff.clear();
        self.background_diff.reset();
        match Document::open_in_repository(&self.root, &path) {
            Ok(document) => {
                self.document = Some(document);
                if self.changes {
                    match workspace.review_base(self.root.clone(), path) {
                        Ok(id) => self.review_request = Some(id),
                        Err(error) => self.message = Some(error),
                    }
                }
            }
            Err(error) => {
                self.document = None;
                self.message = Some(error.to_string());
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        workspace: &Workspace,
        terminal: Option<&Terminal>,
        can_start: bool,
        native_close: bool,
        focus_terminal: bool,
    ) -> (bool, Option<SessionAction>) {
        let mut close = native_close;
        let mut action = None;
        egui::Panel::top("project-header")
            .frame(crate::theme::chrome())
            .show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(self.root.display().to_string());
                    if ui
                        .add_enabled(self.dirty(), egui::Button::new("Save"))
                        .clicked()
                    {
                        self.message = self.save().err();
                    }
                    close |= ui.button("Close project window").clicked();
                });
                if let Some(message) = &self.message {
                    ui.label(message);
                }
            });
        let mut terminal_panel = egui::Panel::bottom("project-terminal").resizable(false);
        if terminal.is_some() {
            terminal_panel = terminal_panel
                .resizable(true)
                .default_size(200.0)
                .min_size(132.0)
                .max_size((ui.available_height() * 0.45).max(132.0));
        }
        terminal_panel
            .frame(crate::theme::chrome())
            .show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Terminal");
                    if let Some(terminal) = terminal {
                        ui.label(&terminal.label);
                        let label = if let Some(status) = terminal.exit_status() {
                            ui.label(status.to_string());
                            "Close session"
                        } else {
                            ui.label("F6 to leave terminal focus");
                            "Stop session"
                        };
                        let button = ui.button(label);
                        if focus_terminal && terminal.exit_status().is_some() {
                            button.request_focus();
                        }
                        if button.clicked() {
                            action = Some(SessionAction::Stop);
                        }
                    } else if ui
                        .add_enabled(can_start, egui::Button::new("Start shell"))
                        .clicked()
                    {
                        action = Some(SessionAction::Start);
                    }
                });
                if let Some(terminal) = terminal {
                    crate::draw_terminal(
                        ui,
                        terminal,
                        &mut false,
                        &mut self.message,
                        focus_terminal,
                    );
                }
            });
        let width = (ui.available_width() * 0.30).clamp(150.0, 340.0);
        egui::Panel::left("project-files")
            .frame(crate::theme::chrome())
            .default_size(width)
            .size_range(145.0..=width)
            .resizable(true)
            .show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let before = self.changes;
                    ui.selectable_value(&mut self.changes, false, "Files");
                    ui.selectable_value(&mut self.changes, true, "Changes");
                    if ui.button("Refresh").clicked() || before != self.changes {
                        if self.changes {
                            self.changed_files = workspace.review(self.root.clone()).err().map(Err);
                        } else {
                            self.file_tree = workspace.browse(self.root.clone()).err().map(Err);
                        }
                    }
                });
                ui.separator();
                let selected = if self.changes {
                    crate::draw_changed_files(ui, self.changed_files.as_ref())
                } else {
                    match &self.file_tree {
                        Some(Ok(tree)) => tree.show(ui),
                        Some(Err(error)) => {
                            ui.label(error);
                            None
                        }
                        None => {
                            ui.label("Reading repository files…");
                            None
                        }
                    }
                };
                if let Some(path) = selected {
                    self.open(path, workspace);
                }
            });
        egui::CentralPanel::default()
            .frame(crate::theme::content())
            .show_inside(ui, |ui| {
                self.show_disk_controls(ui, workspace);
                let Some(document) = &mut self.document else {
                    ui.label("Choose a file to edit or review.");
                    return;
                };
                let name = document
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                ui.heading(name.as_ref());
                let path = document.path.clone();
                let changed = egui::ScrollArea::both()
                    .id_salt("project-editor")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        let editor = egui::TextEdit::multiline(&mut document.text)
                            .id(ui.make_persistent_id(("project-editor", &document.path)))
                            .desired_width(f32::INFINITY)
                            .code_editor();
                        let response = ui.add(editor);
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label(format!("Editor: {name}"));
                        });
                        response.changed()
                    })
                    .inner;
                if changed {
                    self.update_diff();
                }
                ui.heading("Diff");
                match &self.disk_comparison {
                    Some(DiskComparison::Ready(_)) => {
                        ui.label("Changes against the disk snapshot");
                    }
                    Some(DiskComparison::Loading(_)) => {
                        ui.label("Reading the file on disk…");
                        return;
                    }
                    Some(DiskComparison::Unavailable(error)) => {
                        ui.label(format!("Could not compare with disk. {error}"));
                    }
                    None => {
                        if self.review_request.is_some() {
                            ui.label("Reading Git revision…");
                            return;
                        }
                        if let Some(revision) = &self.revision {
                            ui.label(format!("Changes against commit {}", &revision[..12]));
                        }
                    }
                }
                self.background_diff.collect(&mut self.diff);
                if self.background_diff.pending() {
                    ui.label("Updating diff…");
                } else {
                    crate::diff_view::show(ui, &path, &self.diff);
                }
            });
        if close && self.dirty() {
            if native_close {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.close_requested = true;
            close = false;
        }
        (close || self.confirm_close(ui.ctx()), action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secondary_editor_keeps_unsaved_text_when_another_view_saves_first() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = Workspace::start(
            egui::Context::default(),
            Some(directory.path().join("data")),
        );
        let path = directory.path().join("working.txt");
        std::fs::write(&path, "original\n").unwrap();
        let mut main = Document::open(&path).unwrap();
        let mut window = ProjectWindow::new(
            directory.path().to_path_buf(),
            &workspace,
            &egui::Context::default(),
        );
        window.open(PathBuf::from("working.txt"), &workspace);
        window.document.as_mut().unwrap().text = "secondary\n".to_owned();
        main.text = "main\n".to_owned();
        main.save().unwrap();

        assert!(window.save().is_err());
        assert!(window.dirty());
        assert_eq!(window.document.as_ref().unwrap().text, "secondary\n");
        assert_eq!(std::fs::read_to_string(path).unwrap(), "main\n");
    }

    #[test]
    fn obsolete_review_reply_does_not_replace_the_current_document_diff() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path().join("data");
        let workspace = Workspace::start(egui::Context::default(), Some(data));
        let path = directory.path().join("working.txt");
        std::fs::write(&path, "current\n").unwrap();
        let mut window = ProjectWindow::new(
            directory.path().to_path_buf(),
            &workspace,
            &egui::Context::default(),
        );
        window.document = Some(Document::open(&path).unwrap());
        window.review_request = Some(2);
        let reply = |text: &str| {
            Ok(ReviewBase {
                revision: None,
                text: text.to_owned(),
            })
        };
        window.review_loaded(1, reply("obsolete\n"));
        assert_eq!(window.review_request, Some(2));
        assert!(window.diff.is_empty());
        window.review_loaded(2, reply("base\n"));
        assert_eq!(window.review_request, None);
        assert!(window
            .diff
            .iter()
            .any(|(tag, line)| *tag == ChangeTag::Delete && line == "base\n"));
    }
}
