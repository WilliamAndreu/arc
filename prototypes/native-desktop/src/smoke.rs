use crate::{terminal_viewport, ArcDesktop, DiffBase, OpenSource, Terminal, WorkspaceView};
use eframe::{egui, App, Frame, NativeOptions};
use similar::ChangeTag;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

const FIXTURE: &str = "workspace.txt";
const BASELINE: &str = "packaged workspace baseline";
const WORKING_COPY: &str = "packaged workspace working copy";
const UPDATED: &str = "packaged workspace saved\n";
const TERMINAL_OUTPUT: &str = "ARC_PACKAGED_TERMINAL_READY";
const RETURNED_OUTPUT: &str = "ARC_PACKAGED_TERMINAL_RETURNED";
const DECISION: &str = "Keep the workspace fixture format across repositories.";

#[derive(Clone, Copy)]
pub enum Mode {
    Launch,
    Recover,
}

pub fn launch(
    options: NativeOptions,
    marker: &Path,
    mode: Mode,
) -> Result<(), Box<dyn std::error::Error>> {
    let repository = marker
        .parent()
        .ok_or("The smoke marker needs a directory")?
        .join("workspace")
        .canonicalize()?;
    if std::env::current_dir()?.canonicalize()? != repository {
        return Err("The smoke command must run in its temporary workspace fixture".into());
    }
    let result = Rc::new(RefCell::new(None));
    let companion = if cfg!(target_os = "linux") {
        Some(repository.with_file_name("companion").canonicalize()?)
    } else {
        None
    };
    let app_result = Rc::clone(&result);
    let data_directory = marker.with_extension("data");
    eframe::run_native(
        "Arc",
        options,
        Box::new(move |creation| {
            Ok(Box::new(LaunchCheck {
                app: ArcDesktop::new(&creation.egui_ctx, Some(data_directory)),
                repository,
                companion,
                stage: match mode {
                    Mode::Launch => Stage::Home,
                    Mode::Recover => Stage::Recover,
                },
                result: app_result,
            }))
        }),
    )?;
    result
        .borrow_mut()
        .take()
        .ok_or("Arc closed before the packaged workspace check completed")??;
    let marker_text = match mode {
        Mode::Launch => "Arc workspace verified\n",
        Mode::Recover => "Arc workspace recovered\n",
    };
    std::fs::write(marker, marker_text)?;
    Ok(())
}

#[derive(Clone, Copy)]
enum Stage {
    Home,
    Attach,
    Review,
    Verify,
    TerminalOutput(Instant),
    DetachedTerminal(u32, Instant),
    ReturnedTerminal(u32, Instant),
    ReturnedOutput(u32, Instant),
    TerminalExit(Instant),
    RecordDecision,
    AttachCompanion,
    Recover,
    RecoverTrust,
    RecoverApproval,
    RecoverStatus,
    RecoverCompanionApproval,
    CompanionDecision,
    Finished,
}

struct LaunchCheck {
    app: ArcDesktop,
    repository: PathBuf,
    companion: Option<PathBuf>,
    stage: Stage,
    result: Rc<RefCell<Option<Result<(), String>>>>,
}

impl LaunchCheck {
    fn advance(&mut self, context: &egui::Context) -> Result<(), String> {
        if let Some(message) = &self.app.message {
            return Err(message.clone());
        }
        match self.stage {
            Stage::Home if self.app.activity.is_some() => {
                self.app.workspace.attach(self.repository.clone())?;
                self.stage = Stage::Attach;
            }
            Stage::Attach if self.app.repository_status.is_some() => {
                self.app.open_file(Path::new(FIXTURE), OpenSource::Review);
                self.stage = Stage::Review;
            }
            Stage::Attach => {
                self.confirm_repository(self.repository.clone(), true)?;
            }
            Stage::Review if matches!(self.app.diff_base, DiffBase::Revision(_)) => {
                let expected_removal =
                    self.app.diff.iter().any(|(tag, line)| {
                        *tag == ChangeTag::Delete && line.trim_end() == BASELINE
                    });
                if !expected_removal {
                    return Err("The review did not show the committed fixture line".to_owned());
                }
                let document = self
                    .app
                    .document
                    .as_mut()
                    .ok_or("The fixture did not open")?;
                if document.text.trim_end() != WORKING_COPY {
                    return Err("The workspace fixture content is unexpected".to_owned());
                }
                document.text = UPDATED.to_owned();
                self.app.update_diff();
                self.app.save();
                self.stage = Stage::Verify;
                context.request_repaint();
            }
            Stage::Review => {
                if let DiffBase::Unavailable(error) = &self.app.diff_base {
                    return Err(format!(
                        "Arc could not read the committed fixture revision. {error}"
                    ));
                }
            }
            Stage::Recover if self.app.activity.is_some() => {
                if self.app.repository_status.is_some() {
                    return Err("Workspace recovery inspected Git before approval".to_owned());
                }
                let restored = self
                    .app
                    .repositories
                    .iter()
                    .map(|root| root.canonicalize())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| error.to_string())?;
                if !restored
                    .iter()
                    .eq(std::iter::once(&self.repository).chain(self.companion.iter()))
                {
                    return Err("The previously attached repositories were not restored".to_owned());
                }
                if self.companion.is_some() {
                    self.app.decisions.refresh(&self.app.workspace);
                }
                self.stage = Stage::RecoverTrust;
                context.request_repaint();
            }
            Stage::RecoverTrust if self.companion.is_none() || self.decision_visible()? => {
                if self.app.repository_status.is_some() {
                    return Err("Workspace recovery inspected Git before approval".to_owned());
                }
                self.app.workspace.request_trust(self.repository.clone())?;
                self.stage = Stage::RecoverApproval;
            }
            Stage::RecoverApproval => {
                if self.confirm_repository(self.repository.clone(), false)? {
                    self.stage = Stage::RecoverStatus;
                }
            }
            Stage::RecoverStatus => {
                if let Some(status) = &self.app.repository_status {
                    if self.app.repositories.first() != Some(&status.root) || !status.dirty {
                        return Err(
                            "The restored Git status does not show the fixture edit".to_owned()
                        );
                    }
                    self.verify_saved_edit()?;
                    if let Some(companion) = &self.companion {
                        if !self.app.select_repository(companion.clone()) {
                            return Err("The restored companion repository could not be selected"
                                .to_owned());
                        }
                        self.app.workspace.request_trust(companion.clone())?;
                        self.stage = Stage::RecoverCompanionApproval;
                    } else {
                        self.finish(context, Ok(()));
                    }
                }
            }
            Stage::RecoverCompanionApproval => {
                let companion = self.companion.clone().ok_or("Missing companion fixture")?;
                if self.confirm_repository(companion, false)? {
                    self.load_companion_decision();
                }
            }
            Stage::Verify => {
                self.verify_saved_edit()?;
                if cfg!(target_os = "linux") {
                    if self.app.project != self.repository {
                        return Err("The fixture repository is not selected".to_owned());
                    }
                    let terminal = Terminal::start(&self.app.project, context.clone())?;
                    terminal.send(
                        format!("test -f {FIXTURE} && printf '\\n%s\\n' {TERMINAL_OUTPUT}\r")
                            .into_bytes(),
                    )?;
                    self.app
                        .terminals
                        .insert(self.app.project.clone(), terminal);
                    self.stage = Stage::TerminalOutput(Instant::now() + Duration::from_secs(8));
                } else {
                    self.finish(context, Ok(()));
                }
            }
            Stage::TerminalOutput(deadline) => {
                let terminal = self.terminal()?;
                if shows_output(terminal, TERMINAL_OUTPUT) {
                    let pid = terminal
                        .process_id()
                        .ok_or("The fixture shell has no PID")?;
                    self.app.detached_terminal = Some(self.repository.clone());
                    self.stage =
                        Stage::DetachedTerminal(pid, Instant::now() + Duration::from_secs(8));
                    context.request_repaint();
                } else if let Some(status) = terminal.exit_status() {
                    return Err(format!(
                        "The fixture shell exited before returning output. {status}"
                    ));
                } else if Instant::now() >= deadline {
                    return Err("The fixture shell did not return the expected output".to_owned());
                }
            }
            Stage::DetachedTerminal(pid, deadline) => {
                self.running_terminal(pid)?;
                let viewport = terminal_viewport(&self.repository);
                let native_window = context.input(|input| {
                    input
                        .raw
                        .viewports
                        .get(&viewport)
                        .is_some_and(|info| info.native_pixels_per_point.is_some())
                });
                if native_window {
                    context.send_viewport_cmd_to(viewport, egui::ViewportCommand::Close);
                    self.stage =
                        Stage::ReturnedTerminal(pid, Instant::now() + Duration::from_secs(8));
                } else if Instant::now() >= deadline {
                    return Err("The detached terminal did not open a native window".to_owned());
                }
            }
            Stage::ReturnedTerminal(pid, deadline) => {
                let terminal = self.running_terminal(pid)?;
                let viewport = terminal_viewport(&self.repository);
                if self.app.detached_terminal.is_none()
                    && !context.input(|input| input.raw.viewports.contains_key(&viewport))
                {
                    terminal.send(format!("printf '\\n%s\\n' {RETURNED_OUTPUT}\r").into_bytes())?;
                    self.stage =
                        Stage::ReturnedOutput(pid, Instant::now() + Duration::from_secs(8));
                } else if Instant::now() >= deadline {
                    return Err("The terminal window did not close and return to Arc".to_owned());
                }
            }
            Stage::ReturnedOutput(pid, deadline) => {
                let terminal = self.running_terminal(pid)?;
                if shows_output(terminal, RETURNED_OUTPUT) {
                    terminal.send(b"exit 7\r".to_vec())?;
                    self.stage = Stage::TerminalExit(Instant::now() + Duration::from_secs(8));
                } else if Instant::now() >= deadline {
                    return Err("The returned shell did not respond to input".to_owned());
                }
            }
            Stage::TerminalExit(deadline) => {
                if let Some(status) = self.terminal()?.exit_status() {
                    if status.exit_code() != 7 {
                        return Err(format!(
                            "The fixture shell returned an unexpected status. {status}"
                        ));
                    }
                    self.app
                        .workspace
                        .record_decision(self.repository.clone(), DECISION.to_owned())?;
                    self.stage = Stage::RecordDecision;
                } else if Instant::now() >= deadline {
                    return Err("The fixture shell did not exit after receiving input".to_owned());
                }
            }
            Stage::RecordDecision if self.decision_visible()? => {
                let companion = self.companion.as_ref().ok_or("Missing companion fixture")?;
                self.app.workspace.attach(companion.clone())?;
                self.stage = Stage::AttachCompanion;
            }
            Stage::AttachCompanion if self.companion_inspected() => {
                self.load_companion_decision();
            }
            Stage::AttachCompanion => {
                let companion = self.companion.clone().ok_or("Missing companion fixture")?;
                self.confirm_repository(companion, true)?;
            }
            Stage::CompanionDecision if self.decision_visible()? && self.companion_inspected() => {
                self.finish(context, Ok(()));
            }
            _ => {}
        }
        Ok(())
    }

    fn confirm_repository(
        &mut self,
        expected: PathBuf,
        expect_attach: bool,
    ) -> Result<bool, String> {
        let Some((root, attach)) = self.app.trust_candidate.take() else {
            return Ok(false);
        };
        if attach != expect_attach || root != expected {
            return Err("Arc requested approval of the wrong repository".to_owned());
        }
        self.app.workspace.approve(root, attach)?;
        Ok(true)
    }

    fn load_companion_decision(&mut self) {
        self.app.view = WorkspaceView::Decisions;
        self.app.decisions.refresh(&self.app.workspace);
        self.stage = Stage::CompanionDecision;
    }

    fn decision_visible(&self) -> Result<bool, String> {
        let Some(items) = self.app.decisions.items() else {
            return Ok(false);
        };
        let items = items?;
        if matches!(items, [decision] if decision.source == self.repository && decision.text == DECISION)
        {
            Ok(true)
        } else {
            Err("The work item did not return the decision with its original repository".to_owned())
        }
    }

    fn companion_inspected(&self) -> bool {
        self.app.repository_status.as_ref().is_some_and(|status| {
            Some(&status.root) == self.companion.as_ref() && status.root == self.app.project
        })
    }

    fn terminal(&self) -> Result<&Terminal, String> {
        self.app
            .terminals
            .get(&self.app.project)
            .ok_or_else(|| "The fixture shell session disappeared".to_owned())
    }

    fn running_terminal(&self, pid: u32) -> Result<&Terminal, String> {
        let terminal = self.terminal()?;
        if terminal.process_id() != Some(pid) || terminal.exit_status().is_some() {
            return Err(
                "Detaching or returning the terminal interrupted its original shell".to_owned(),
            );
        }
        Ok(terminal)
    }

    fn verify_saved_edit(&self) -> Result<(), String> {
        let text = std::fs::read_to_string(self.repository.join(FIXTURE))
            .map_err(|error| error.to_string())?;
        if text != UPDATED {
            return Err("The fixture edit was not saved to disk".to_owned());
        }
        Ok(())
    }

    fn finish(&mut self, context: &egui::Context, result: Result<(), String>) {
        self.stage = Stage::Finished;
        *self.result.borrow_mut() = Some(result);
        context.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

fn shows_output(terminal: &Terminal, expected: &str) -> bool {
    terminal
        .screen()
        .lines()
        .any(|line| line.trim() == expected)
}

impl App for LaunchCheck {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.app.ui(ui, frame);
        if !matches!(self.stage, Stage::Finished) {
            if let Err(error) = self.advance(ui.ctx()) {
                self.finish(ui.ctx(), Err(error));
            }
        }
    }
}
