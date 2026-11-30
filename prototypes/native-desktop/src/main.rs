#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod document;
mod terminal;

use document::Document;
use eframe::egui::{self, Color32, RichText, TextEdit};
use similar::{ChangeTag, TextDiff};
use std::path::{Path, PathBuf};
use std::time::Duration;
use terminal::Terminal;

struct ArcDesktop {
    path: String,
    project: PathBuf,
    document: Option<Document>,
    terminal: Option<Terminal>,
    terminal_focused: bool,
    message: Option<String>,
    diff: Vec<(ChangeTag, String)>,
}

impl ArcDesktop {
    fn new(context: &egui::Context) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(23, 25, 29);
        visuals.extreme_bg_color = Color32::from_rgb(17, 19, 22);
        visuals.selection.bg_fill = Color32::from_rgb(48, 70, 91);
        context.set_visuals(visuals);
        Self {
            path: String::new(),
            project: std::env::current_dir().unwrap_or_default(),
            document: None,
            terminal: None,
            terminal_focused: false,
            message: None,
            diff: Vec::new(),
        }
    }

    fn update_diff(&mut self) {
        self.diff = self
            .document
            .as_ref()
            .map(|document| {
                TextDiff::configure()
                    .timeout(Duration::from_millis(20))
                    .diff_lines(&document.original, &document.text)
                    .iter_all_changes()
                    .map(|change| (change.tag(), change.value().to_owned()))
                    .collect()
            })
            .unwrap_or_default();
    }

    fn open(&mut self) {
        if self.document.as_ref().is_some_and(Document::dirty) {
            self.message = Some("Save the current file before opening another one.".to_owned());
            return;
        }
        match Document::open(&self.project.join(Path::new(&self.path))) {
            Ok(document) => {
                self.document = Some(document);
                self.message = None;
                self.update_diff();
            }
            Err(error) => self.message = Some(error.to_string()),
        }
    }

    fn save(&mut self) {
        if let Some(document) = self.document.as_mut().filter(|document| document.dirty()) {
            self.message = document.save().err().map(|error| error.to_string());
        }
    }

    fn show_terminal(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Terminal");
            if self.terminal.is_some() {
                ui.label("F6 to leave terminal focus");
            }
            if self.terminal.is_none() && ui.button("Start shell").clicked() {
                match Terminal::start(&self.project, ui.ctx().clone()) {
                    Ok(terminal) => self.terminal = Some(terminal),
                    Err(error) => self.message = Some(error),
                }
            }
            if self.terminal.is_some() && ui.button("Stop shell").clicked() {
                self.terminal = None;
            }
        });
        self.terminal_focused = false;
        if let Some(terminal) = self.terminal.as_ref() {
            egui::ScrollArea::both()
                .id_salt("terminal-output")
                .max_height(158.0)
                .show(ui, |ui| {
                    let screen = terminal.screen();
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 140.0),
                        egui::Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &screen)
                    });
                    ui.painter().text(
                        rect.left_top() + egui::vec2(6.0, 4.0),
                        egui::Align2::LEFT_TOP,
                        screen,
                        egui::TextStyle::Monospace.resolve(ui.style()),
                        ui.visuals().text_color(),
                    );
                    if response.clicked() {
                        response.request_focus();
                    }
                    self.terminal_focused = response.has_focus();
                    if self.terminal_focused {
                        ui.memory_mut(|memory| {
                            memory.set_focus_lock_filter(
                                response.id,
                                egui::EventFilter {
                                    tab: true,
                                    horizontal_arrows: true,
                                    vertical_arrows: true,
                                    escape: true,
                                },
                            );
                        });
                        ui.painter().rect_stroke(
                            response.rect,
                            3,
                            egui::Stroke::new(1.0_f32, Color32::from_rgb(138, 183, 230)),
                            egui::StrokeKind::Inside,
                        );
                        if ui.input(|input| input.key_pressed(egui::Key::F6)) {
                            response.surrender_focus();
                            self.terminal_focused = false;
                            return;
                        }
                        let result = ui.input(|input| terminal.input(&input.events));
                        if let Err(error) = result {
                            self.message = Some(error);
                        }
                    }
                });
        }
    }
}

impl eframe::App for ArcDesktop {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        if !self.terminal_focused
            && context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S))
        {
            self.save();
        }
        egui::Panel::top("workspace").show_inside(ui, |ui| {
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                ui.heading("Arc");
                ui.separator();
                ui.label(self.project.display().to_string());
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("File");
                ui.add(
                    TextEdit::singleline(&mut self.path)
                        .hint_text("Path relative to the workspace")
                        .desired_width(360.0),
                );
                if ui.button("Open").clicked() {
                    self.open();
                }
                let dirty = self.document.as_ref().is_some_and(Document::dirty);
                if ui.add_enabled(dirty, egui::Button::new("Save")).clicked() {
                    self.save();
                }
            });
            if let Some(message) = &self.message {
                ui.colored_label(Color32::from_rgb(247, 170, 141), message);
            }
            ui.add_space(5.0);
        });
        let terminal_panel = if self.terminal.is_some() {
            egui::Panel::bottom("terminal-open")
                .resizable(true)
                .min_size(174.0)
        } else {
            egui::Panel::bottom("terminal-closed").resizable(false)
        };
        terminal_panel.show_inside(ui, |ui| self.show_terminal(ui));
        egui::CentralPanel::default().show_inside(ui, |ui| {
            if let Some(document) = &mut self.document {
                let mut changed = false;
                ui.columns(2, |panes| {
                    panes[0].strong(
                        document
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                    );
                    if document.dirty() {
                        panes[0].label("Unsaved changes");
                    }
                    egui::ScrollArea::both()
                        .id_salt("editor")
                        .show(&mut panes[0], |ui| {
                            changed = ui
                                .add(
                                    TextEdit::multiline(&mut document.text)
                                        .code_editor()
                                        .desired_width(f32::INFINITY),
                                )
                                .changed();
                        });
                    panes[1].strong("Changes since opening");
                    egui::ScrollArea::both()
                        .id_salt("diff")
                        .show(&mut panes[1], |ui| {
                            if !self.diff.iter().any(|(tag, _)| *tag != ChangeTag::Equal) {
                                ui.label("No changes.");
                            } else {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for (tag, text) in &self.diff {
                                    let (prefix, color) = match tag {
                                        ChangeTag::Delete => {
                                            ("−", Color32::from_rgb(249, 166, 161))
                                        }
                                        ChangeTag::Insert => {
                                            ("+", Color32::from_rgb(151, 224, 182))
                                        }
                                        ChangeTag::Equal => (" ", Color32::from_gray(175)),
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "{prefix} {}",
                                            text.trim_end_matches(['\r', '\n'])
                                        ))
                                        .monospace()
                                        .color(color),
                                    );
                                }
                            }
                        });
                });
                if changed {
                    self.update_diff();
                    context.request_repaint();
                }
            } else {
                ui.heading("Review a file");
                ui.label("Open a text file to edit it and inspect your changes beside it.");
            }
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 700.0])
            .with_min_inner_size([670.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Arc",
        options,
        Box::new(|creation| Ok(Box::new(ArcDesktop::new(&creation.egui_ctx)))),
    )
}
