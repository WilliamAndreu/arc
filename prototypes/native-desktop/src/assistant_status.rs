use arc_workspace::assistant::{Assistant, CliStatus, SignInStatus};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

const PROVIDERS: [(Assistant, &str); 2] = [
    (Assistant::Codex, "Codex"),
    (Assistant::ClaudeCode, "Claude Code"),
];

#[derive(Default)]
pub struct AssistantStatus {
    open: bool,
    checked_project: Option<PathBuf>,
    pending: Option<Receiver<[CliStatus; 2]>>,
    result: Option<Result<[CliStatus; 2], String>>,
}

impl AssistantStatus {
    pub fn open(&mut self, context: &egui::Context, project: &Path) {
        self.open = true;
        if self.pending.is_none() {
            self.check(context, project);
        }
    }

    fn check(&mut self, context: &egui::Context, project: &Path) {
        self.checked_project = Some(project.to_path_buf());
        self.result = None;
        let project = project.to_path_buf();
        let context = context.clone();
        let (send, receive) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("assistant-status".to_owned())
            .spawn(move || {
                let result = PROVIDERS.map(|(assistant, _)| assistant.probe(&project));
                let _ = send.send(result);
                context.request_repaint();
            }) {
            Ok(_) => self.pending = Some(receive),
            Err(_) => self.result = Some(Err("Could not start the assistant check.".to_owned())),
        }
    }

    pub fn show(&mut self, context: &egui::Context, project: &Path) {
        if let Some(result) = self.pending.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(result) => {
                    self.pending = None;
                    self.result = Some(Ok(result));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.result = Some(Err("Assistant check interrupted.".to_owned()));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut open = self.open;
        egui::Window::new("Assistant availability")
            .open(&mut open)
            .collapsible(false)
            .default_pos(egui::pos2(16.0, context.content_rect().bottom() - 166.0))
            .default_width(320.0)
            .show(context, |ui| {
                if self.pending.is_some() {
                    ui.label("Checking the installed command-line tools…");
                } else if self.checked_project.as_deref() != Some(project) {
                    ui.label("Check availability for the selected repository.");
                } else if let Some(result) = &self.result {
                    match result {
                        Ok(statuses) => {
                            egui::Grid::new("assistant-cli-statuses")
                                .spacing([14.0, 8.0])
                                .show(ui, |ui| {
                                    for ((_, name), status) in PROVIDERS.iter().zip(statuses) {
                                        ui.strong(*name);
                                        ui.label(status_label(status));
                                        ui.end_row();
                                    }
                                });
                        }
                        Err(error) => {
                            ui.label(error);
                        }
                    }
                }
                ui.add_space(6.0);
                if ui
                    .add_enabled(
                        self.pending.is_none(),
                        egui::Button::new("Check assistants"),
                    )
                    .clicked()
                {
                    self.check(context, project);
                }
            });
        self.open = open;
    }
}

fn status_label(status: &CliStatus) -> String {
    match status {
        CliStatus::NotInstalled => "Unavailable in PATH".to_owned(),
        CliStatus::Unavailable => "Status unavailable".to_owned(),
        CliStatus::Detected { version, sign_in } => {
            let version = version.as_deref().unwrap_or("Version unavailable");
            let sign_in = match sign_in {
                SignInStatus::SignedIn => "Signed in",
                SignInStatus::SignedOut => "Signed out",
                SignInStatus::Unknown => "Sign-in status unavailable",
            };
            format!("{version} · {sign_in}")
        }
    }
}
