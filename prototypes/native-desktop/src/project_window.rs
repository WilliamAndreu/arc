use crate::document::Document;
use crate::file_tree::FileTree;
use crate::terminal::Terminal;
use crate::workspace::{ReviewBase, Workspace};
use arc_workspace::git::ChangedFile;
use eframe::egui;
use similar::{ChangeTag, TextDiff};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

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
    review_request: Option<u64>,
    revision: Option<String>,
    diff: Vec<(ChangeTag, String)>,
    pub message: Option<String>,
}

impl ProjectWindow {
    pub fn new(root: PathBuf, workspace: &Workspace) -> Self {
        let file_tree = workspace.browse(root.clone()).err().map(Err);
        Self {
            root,
            file_tree,
            changed_files: None,
            changes: false,
            document: None,
            review_request: None,
            revision: None,
            diff: Vec::new(),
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
                    self.diff = TextDiff::configure()
                        .timeout(Duration::from_millis(20))
                        .diff_lines(&base.text, &document.text)
                        .iter_all_changes()
                        .map(|change| (change.tag(), change.value().to_owned()))
                        .collect();
                }
            }
            Err(error) => self.message = Some(error),
        }
    }

    fn open(&mut self, path: PathBuf, workspace: &Workspace) {
        self.message = None;
        self.review_request = None;
        self.revision = None;
        self.diff.clear();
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
    ) -> (bool, Option<SessionAction>) {
        let mut close = false;
        let mut action = None;
        egui::Panel::top("project-header")
            .frame(crate::theme::chrome())
            .show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(self.root.display().to_string());
                    close = ui.button("Close project window").clicked();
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
                        if ui.button(label).clicked() {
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
                    crate::draw_terminal(ui, terminal, &mut false, &mut self.message);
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
                let Some(document) = &self.document else {
                    ui.label("Choose a file to read or review.");
                    return;
                };
                let name = document
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                ui.heading(name.as_ref());
                if let Some(revision) = &self.revision {
                    ui.label(format!("Changes against commit {}", &revision[..12]));
                } else if self.review_request.is_some() {
                    ui.label("Reading Git revision…");
                }
                if self.revision.is_some() || !self.diff.is_empty() {
                    crate::draw_diff(ui, &self.diff);
                } else {
                    egui::ScrollArea::both().show(ui, |ui| {
                        let mut text = document.text.as_str();
                        let response = ui.add(egui::TextEdit::multiline(&mut text).code_editor());
                        ui.ctx().accesskit_node_builder(response.id, |node| {
                            node.set_label(format!("File preview: {name}"));
                            node.set_read_only();
                        });
                    });
                }
            });
        (close, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsolete_review_reply_does_not_replace_the_current_document_diff() {
        let directory = tempfile::tempdir().unwrap();
        let data = directory.path().join("data");
        let workspace = Workspace::start(egui::Context::default(), Some(data));
        let path = directory.path().join("working.txt");
        std::fs::write(&path, "current\n").unwrap();
        let mut window = ProjectWindow::new(directory.path().to_path_buf(), &workspace);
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
