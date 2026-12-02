use arc_workspace::assistant::{Assistant, SignInStatus};
use eframe::egui;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct CodexLogin {
    active: Option<LoginWorker>,
    message: Option<String>,
}

struct LoginWorker {
    cancel: Option<Sender<()>>,
    result: Receiver<io::Result<Option<String>>>,
}

impl CodexLogin {
    pub fn busy(&self) -> bool {
        self.active.is_some()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, project: &Path) -> Option<String> {
        let connected = self.update();
        if let Some(active) = &mut self.active {
            ui.horizontal_wrapped(|ui| {
                ui.label(if active.cancel.is_some() {
                    "Complete Codex sign-in in your browser."
                } else {
                    "Cancelling Codex sign-in…"
                });
                if ui
                    .add_enabled(active.cancel.is_some(), egui::Button::new("Cancel sign-in"))
                    .clicked()
                {
                    request_cancel(active);
                }
            });
        } else if ui.button("Connect Codex").clicked() {
            self.start(ui.ctx(), project);
        }
        if let Some(message) = &self.message {
            ui.label(message);
        }
        connected
    }

    pub fn cancel_for_close(&mut self) -> bool {
        self.update();
        if let Some(active) = &mut self.active {
            request_cancel(active);
            return true;
        }
        false
    }

    fn update(&mut self) -> Option<String> {
        let result = match self.active.as_ref()?.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(io::Error::other("The sign-in worker stopped")),
            Err(TryRecvError::Empty) => return None,
        };
        self.active = None;
        match result {
            Ok(Some(profile)) => {
                self.message = Some("Codex profile connected.".to_owned());
                Some(profile)
            }
            Ok(None) => {
                self.message = Some("Codex sign-in cancelled.".to_owned());
                None
            }
            Err(error) => {
                self.message = Some(error.to_string());
                None
            }
        }
    }

    fn start(&mut self, context: &egui::Context, project: &Path) {
        self.message = None;
        let (cancel, cancelled) = mpsc::channel();
        let (sender, result) = mpsc::sync_channel(1);
        let context = context.clone();
        let project = project.to_owned();
        let worker = std::thread::Builder::new()
            .name("prometheus-codex-login".to_owned())
            .spawn(move || {
                let _ = sender.send(connect(&project, cancelled));
                context.request_repaint();
            });
        if worker.is_ok() {
            self.active = Some(LoginWorker {
                cancel: Some(cancel),
                result,
            });
        } else {
            self.message = Some("Could not start Codex sign-in.".to_owned());
        }
    }
}

fn request_cancel(worker: &mut LoginWorker) {
    if let Some(sender) = worker.cancel.take() {
        let _ = sender.send(());
    }
}

fn connect(project: &Path, cancelled: Receiver<()>) -> io::Result<Option<String>> {
    let profile = managed_profile()?;
    let status = Assistant::codex_profile_status(project, &profile)?;
    if status != SignInStatus::SignedIn {
        let mut command = Assistant::codex_profile_login(project, &profile)?;
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if !matches!(cancelled.try_recv(), Err(TryRecvError::Empty)) {
            return Ok(None);
        }
        let mut child = command.spawn()?;
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            if !matches!(cancelled.try_recv(), Err(TryRecvError::Empty)) {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }
            if let Some(exit) = child.try_wait()? {
                if !exit.success()
                    || Assistant::codex_profile_status(project, &profile)? != SignInStatus::SignedIn
                {
                    return Err(io::Error::other(
                        "Codex sign-in did not complete. Try again.",
                    ));
                }
                break;
            }
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Codex sign-in timed out. Try again.",
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    profile
        .into_os_string()
        .into_string()
        .map(Some)
        .map_err(|_| io::Error::other("The Codex profile path is not representable as text"))
}

fn managed_profile() -> io::Result<PathBuf> {
    let directories = directories::ProjectDirs::from("dev", "Arc", "Arc")
        .ok_or_else(|| io::Error::other("Could not locate Arc's local data directory"))?;
    let root = directories.data_local_dir();
    std::fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let profile = root.join("prometheus-codex");
    match std::fs::DirBuilder::new().mode(0o700).create(&profile) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error),
    }
    if !profile.symlink_metadata()?.is_dir() {
        return Err(io::Error::other(
            "Arc's dedicated Codex profile must be a local directory",
        ));
    }
    Ok(profile)
}
