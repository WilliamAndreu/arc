#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assistant_status;
mod decisions;
mod diff_view;
mod document;
mod file_tree;
mod find;
mod github_review;
mod home;
mod jira_issue;
mod line_diff;
mod project_rules;
mod project_window;
#[cfg(target_os = "linux")]
mod prometheus_login;
mod prometheus_preflight;
mod prometheus_report;
#[cfg(target_os = "linux")]
mod prometheus_run;
mod smoke;
mod syntax;
mod terminal;
mod theme;
mod verification;
mod workspace;

use arc_workspace::assistant::{Assistant, SessionMode};
use arc_workspace::git::{ChangedFile, RepositoryStatus};
use arc_workspace::storage::SavedVerification;
use assistant_status::AssistantStatus;
use decisions::Decisions;
use document::Document;
use eframe::egui::{self, Color32, RichText, TextEdit};
use file_tree::FileTree;
use find::FindInFile;
use github_review::RemoteReview;
use jira_issue::JiraIssue;
use project_window::{ProjectWindow, SessionAction};
use prometheus_preflight::PrometheusPreflight;
use prometheus_report::PrometheusReport;
use similar::ChangeTag;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use syntax::SyntaxHighlighting;
use terminal::Terminal;
use verification::VerificationView;
use workspace::{Workspace, WorkspaceEvent};

const MAX_OPEN_TERMINALS: usize = 4;

#[derive(PartialEq)]
enum WorkspaceView {
    Home,
    Review,
    Decisions,
    Verification,
    RemoteReview,
    Jira,
    Prometheus,
}

enum DiffBase {
    Opening,
    Loading,
    Revision(Option<String>),
    Unavailable(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FilePanel {
    Browse,
    Changes,
}

#[derive(Clone, Copy)]
enum OpenSource {
    Manual,
    Browse,
    Review,
}

enum DiskComparison {
    Loading(u64),
    Ready(String),
    Unavailable(String),
}

struct HomeProjectRequest {
    repository: PathBuf,
    panel: FilePanel,
    approved: bool,
}

#[derive(Default)]
struct DialogFocus {
    previous: Option<egui::Id>,
    opened: bool,
    pending_return: Option<egui::Id>,
}

impl DialogFocus {
    fn begin(&mut self, context: &egui::Context) -> bool {
        if self.opened {
            return false;
        }
        self.opened = true;
        if self.previous.is_none() {
            self.previous = context.memory(|memory| memory.focused());
        }
        true
    }

    fn restore(&mut self, context: &egui::Context) {
        self.opened = false;
        self.pending_return = self.previous.take();
        if self.pending_return.is_some() {
            context.request_repaint();
        }
    }

    fn restore_when_closed(&mut self, context: &egui::Context) {
        let Some(id) = self.pending_return else {
            return;
        };
        if context.memory(|memory| memory.top_modal_layer().is_none()) {
            self.pending_return = None;
            context.memory_mut(|memory| memory.request_focus(id));
        } else {
            context.request_repaint();
        }
    }
}

fn name_dialog(ui: &egui::Ui, title: &str) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
        node.set_role(egui::accesskit::Role::Dialog);
        node.set_label(title);
        node.set_modal();
    });
}

struct ArcDesktop {
    confirm_close: bool,
    close_approved: bool,
    close_focus: DialogFocus,
    #[cfg(target_os = "linux")]
    prometheus_close_pending: bool,
    path: String,
    project: PathBuf,
    document: Option<Document>,
    terminals: HashMap<PathBuf, Terminal>,
    detached_terminal: Option<PathBuf>,
    project_window: Option<ProjectWindow>,
    workspace: Workspace,
    repository_path: String,
    repositories: Vec<PathBuf>,
    approved_repositories: std::collections::HashSet<PathBuf>,
    trust_candidate: Option<(PathBuf, bool)>,
    trust_focus: DialogFocus,
    repository_status: Option<RepositoryStatus>,
    file_panel: Option<FilePanel>,
    pending_home_panel: Option<HomeProjectRequest>,
    changed_files: Option<Result<Arc<[ChangedFile]>, String>>,
    file_tree: Option<Result<Arc<FileTree>, String>>,
    terminal_focused: bool,
    focus_terminal_in: Option<egui::ViewportId>,
    launch_assistant: Option<Assistant>,
    resume_assistant: bool,
    resume_session: String,
    assistant_status: AssistantStatus,
    model: String,
    view: WorkspaceView,
    decisions: Decisions,
    verification: VerificationView,
    remote_review: RemoteReview,
    prometheus_report: PrometheusReport,
    prometheus_preflight: PrometheusPreflight,
    show_prometheus_preflight: bool,
    jira_issue: JiraIssue,
    activity: Option<[u32; 84]>,
    verification_attention: Option<Result<Vec<SavedVerification>, String>>,
    calendar_selection: usize,
    message: Option<String>,
    diff: Vec<(ChangeTag, String)>,
    background_diff: line_diff::Background,
    diff_base: DiffBase,
    review_request_id: u64,
    find: FindInFile,
    syntax: SyntaxHighlighting,
    disk_comparison: Option<DiskComparison>,
}

impl ArcDesktop {
    fn new(context: &egui::Context, data_directory: Option<PathBuf>) -> Self {
        theme::apply(context);
        Self {
            confirm_close: false,
            close_approved: false,
            close_focus: DialogFocus::default(),
            #[cfg(target_os = "linux")]
            prometheus_close_pending: false,
            path: String::new(),
            project: std::env::current_dir().unwrap_or_default(),
            document: None,
            terminals: HashMap::new(),
            detached_terminal: None,
            project_window: None,
            workspace: Workspace::start(context.clone(), data_directory),
            repository_path: String::new(),
            repositories: Vec::new(),
            approved_repositories: std::collections::HashSet::new(),
            trust_candidate: None,
            trust_focus: DialogFocus::default(),
            repository_status: None,
            file_panel: None,
            pending_home_panel: None,
            changed_files: None,
            file_tree: None,
            terminal_focused: false,
            focus_terminal_in: None,
            launch_assistant: None,
            resume_assistant: false,
            resume_session: String::new(),
            assistant_status: AssistantStatus::default(),
            model: String::new(),
            view: WorkspaceView::Home,
            decisions: Decisions::default(),
            verification: VerificationView::default(),
            remote_review: RemoteReview::default(),
            prometheus_report: PrometheusReport::default(),
            prometheus_preflight: PrometheusPreflight::default(),
            show_prometheus_preflight: false,
            jira_issue: JiraIssue::default(),
            activity: None,
            verification_attention: None,
            calendar_selection: 83,
            message: None,
            diff: Vec::new(),
            background_diff: line_diff::Background::new(context),
            diff_base: DiffBase::Opening,
            review_request_id: 0,
            find: FindInFile::default(),
            syntax: SyntaxHighlighting::default(),
            disk_comparison: None,
        }
    }

    fn update_diff(&mut self) {
        self.diff = self
            .document
            .as_ref()
            .map(|document| {
                let base = match &self.disk_comparison {
                    Some(DiskComparison::Ready(text)) => text,
                    _ => &document.original,
                };
                self.background_diff.update(base, &document.text)
            })
            .unwrap_or_default();
    }

    fn open(&mut self) {
        let path = self.project.join(Path::new(&self.path));
        self.open_file(&path, OpenSource::Manual);
    }

    fn open_file(&mut self, path: &Path, source: OpenSource) {
        if self.document.as_ref().is_some_and(Document::dirty) {
            self.message = Some("Save the current file before opening another one.".to_owned());
            return;
        }
        let result = match source {
            OpenSource::Manual => Document::open(path),
            OpenSource::Browse | OpenSource::Review => {
                Document::open_in_repository(&self.project, path)
            }
        };
        match result {
            Ok(document) => {
                self.document = Some(document);
                self.message = None;
                self.view = WorkspaceView::Review;
                self.diff_base = DiffBase::Opening;
                self.disk_comparison = None;
                if matches!(source, OpenSource::Review) {
                    self.diff_base = match self
                        .workspace
                        .review_base(self.project.clone(), path.to_path_buf())
                    {
                        Ok(id) => {
                            self.review_request_id = id;
                            DiffBase::Loading
                        }
                        Err(error) => DiffBase::Unavailable(error),
                    };
                }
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

    fn compare_disk(&mut self) {
        if let Some(document) = &self.document {
            self.disk_comparison = Some(match self.workspace.compare_disk(document.path.clone()) {
                Ok(id) => DiskComparison::Loading(id),
                Err(error) => DiskComparison::Unavailable(error),
            });
            self.update_diff();
        }
    }

    fn has_unsaved_documents(&self) -> bool {
        self.document.as_ref().is_some_and(Document::dirty)
            || self
                .project_window
                .as_ref()
                .is_some_and(ProjectWindow::dirty)
    }

    fn handle_window_close(&mut self, context: &egui::Context) {
        let close_requested = context.input(|input| input.viewport().close_requested());
        if close_requested && !self.close_approved && self.has_unsaved_documents() {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        if !self.confirm_close {
            #[cfg(target_os = "linux")]
            if close_requested || self.prometheus_close_pending {
                let was_pending = self.prometheus_close_pending;
                self.prometheus_close_pending = self.prometheus_preflight.cancel_for_close();
                if self.prometheus_close_pending {
                    context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                } else if was_pending {
                    context.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            return;
        }

        let title = "Unsaved changes";
        let opening = self.close_focus.begin(context);
        let modal = egui::Modal::new(egui::Id::new("unsaved-close")).show(context, |ui| {
            name_dialog(ui, title);
            ui.heading(title);
            ui.label("Save your changes before closing Arc?");
            if let Some(message) = &self.message {
                ui.colored_label(Color32::from_rgb(247, 170, 141), message);
            }
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                if opening {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    self.confirm_close = false;
                }
                if ui.button("Discard and close").clicked() {
                    self.close_approved = true;
                }
                if ui.button("Save and close").clicked() {
                    self.message = None;
                    self.save();
                    if self.message.is_none() {
                        if let Some(window) = &mut self.project_window {
                            self.message = window.save().err();
                        }
                    }
                    self.close_approved = !self.has_unsaved_documents();
                }
            });
        });
        if modal.should_close() {
            self.confirm_close = false;
        }
        if !self.confirm_close || self.close_approved {
            if self.trust_candidate.is_some() {
                self.close_focus = DialogFocus::default();
                self.trust_focus.opened = false;
            } else {
                self.close_focus.restore(context);
            }
        }
        if self.close_approved {
            self.confirm_close = false;
            #[cfg(target_os = "linux")]
            if self.prometheus_preflight.cancel_for_close() {
                self.prometheus_close_pending = true;
                return;
            }
            context.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn update_workspace(&mut self, context: &egui::Context) {
        while let Ok(event) = self.workspace.events.try_recv() {
            match event {
                Ok(WorkspaceEvent::Loaded(repositories)) => {
                    self.project = repositories
                        .first()
                        .cloned()
                        .unwrap_or_else(|| self.project.clone());
                    self.repositories = repositories;
                }
                Ok(WorkspaceEvent::TrustCandidate { root, attach }) => {
                    self.trust_candidate = Some((root, attach));
                }
                Ok(WorkspaceEvent::Attached(status)) => {
                    self.approved_repositories.insert(status.root.clone());
                    if !self.repositories.contains(&status.root) {
                        self.repositories.push(status.root.clone());
                    }
                    if self.select_repository(status.root.clone()) {
                        self.repository_status = Some(status);
                    }
                }
                Ok(WorkspaceEvent::Inspected(status)) => {
                    if self.pending_home_panel.as_ref().is_some_and(|request| {
                        request.approved && request.repository == status.root
                    }) {
                        let request = self.pending_home_panel.take().unwrap();
                        if self.view == WorkspaceView::Home
                            && self.select_repository(request.repository)
                        {
                            self.trust_focus.pending_return = None;
                            context.memory_mut(|memory| {
                                if let Some(id) = memory.focused() {
                                    memory.surrender_focus(id);
                                }
                            });
                            self.view = WorkspaceView::Review;
                            self.file_panel = Some(request.panel);
                        }
                    }
                    let newly_approved = self.approved_repositories.insert(status.root.clone());
                    if status.root == self.project {
                        self.repository_status = Some(status);
                        if newly_approved {
                            if let Some(panel) = self.file_panel {
                                self.refresh_file_panel(panel);
                            }
                            if self.view == WorkspaceView::Verification {
                                self.verification.refresh(&self.project, &self.workspace);
                            }
                        }
                    }
                }
                Ok(WorkspaceEvent::Activity(counts)) => self.activity = Some(*counts),
                Ok(WorkspaceEvent::JiraLink(result)) => self.jira_issue.link_updated(result),
                Ok(WorkspaceEvent::VerificationAttention(checks)) => {
                    self.verification_attention = Some(checks);
                }
                Ok(WorkspaceEvent::Decisions(items)) => self.decisions.loaded(items),
                Ok(WorkspaceEvent::DecisionSaved(result)) => {
                    self.decisions.saved(result, &self.workspace);
                }
                Ok(WorkspaceEvent::ChangedFiles(root, result)) => {
                    if let Some(window) = self
                        .project_window
                        .as_mut()
                        .filter(|window| window.root == root)
                    {
                        window.changed_files = Some(result.clone());
                    }
                    if root == self.project {
                        self.changed_files = Some(result);
                    }
                }
                Ok(WorkspaceEvent::FileTree(root, result)) => {
                    if let Some(window) = self
                        .project_window
                        .as_mut()
                        .filter(|window| window.root == root)
                    {
                        window.file_tree = Some(result.clone());
                    }
                    if root == self.project {
                        self.file_tree = Some(result);
                    }
                }
                Ok(WorkspaceEvent::ReviewBase(id, result))
                    if id == self.review_request_id
                        && matches!(self.diff_base, DiffBase::Loading) =>
                {
                    if let Some(document) = &mut self.document {
                        self.diff_base = match result {
                            Ok(base) => {
                                document.original = base.text;
                                DiffBase::Revision(base.revision)
                            }
                            Err(error) => DiffBase::Unavailable(error),
                        };
                        self.update_diff();
                    }
                }
                Ok(WorkspaceEvent::ReviewBase(id, result)) => {
                    if let Some(window) = &mut self.project_window {
                        window.review_loaded(id, result);
                    }
                }
                Ok(WorkspaceEvent::VerificationLoaded(project, result)) => {
                    if let Ok(snapshot) = &result {
                        if snapshot.status.root == self.project {
                            self.repository_status = Some(snapshot.status.clone());
                        }
                    }
                    self.verification.loaded(&project, result);
                }
                Ok(WorkspaceEvent::VerificationRecorded(project, result)) => {
                    if let Ok(snapshot) = &result {
                        if snapshot.status.root == self.project {
                            self.repository_status = Some(snapshot.status.clone());
                        }
                    }
                    self.verification.recorded(&project, result);
                }
                Ok(WorkspaceEvent::DiskVersion(id, result)) => {
                    if matches!(self.disk_comparison, Some(DiskComparison::Loading(pending)) if id == pending)
                    {
                        self.disk_comparison = Some(match result {
                            Ok(text) => DiskComparison::Ready(text),
                            Err(error) => DiskComparison::Unavailable(error),
                        });
                        self.update_diff();
                    } else if let Some(window) = &mut self.project_window {
                        window.disk_loaded(id, result);
                    }
                }
                Err(message) => {
                    if self.trust_candidate.is_none() {
                        self.pending_home_panel = None;
                    }
                    self.message = Some(message);
                }
            }
        }
    }

    fn select_repository(&mut self, path: PathBuf) -> bool {
        if path == self.project {
            return true;
        }
        if self.document.as_ref().is_some_and(Document::dirty) {
            self.message = Some("Save your changes before switching repositories.".to_owned());
            return false;
        }
        self.project = path;
        self.document = None;
        self.diff.clear();
        self.background_diff.reset();
        self.diff_base = DiffBase::Opening;
        self.disk_comparison = None;
        self.path.clear();
        self.repository_status = None;
        self.message = None;
        self.file_tree = None;
        self.changed_files = None;
        if self.approved_repositories.contains(&self.project) {
            if let Some(panel) = self.file_panel {
                self.refresh_file_panel(panel);
            }
        }
        true
    }

    fn show_repository_trust(&mut self, context: &egui::Context) {
        let Some((root, attach)) = self.trust_candidate.as_ref() else {
            return;
        };
        let title = "Trust this repository?";
        let opening = self.trust_focus.begin(context);
        let modal = egui::Modal::new(egui::Id::new("repository-trust")).show(context, |ui| {
            name_dialog(ui, title);
            ui.heading(title);
            ui.label(root.display().to_string());
            ui.label("Git may run configured helpers when inspecting this repository. Approval lasts until Arc closes.");
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancel");
                if opening {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    return Some(false);
                }
                ui.button("Trust and inspect").clicked().then_some(true)
            }).inner
        });
        let mut approved_home_request = false;
        if modal.inner == Some(true) {
            self.message = self.workspace.approve(root.clone(), *attach).err();
            if !attach && self.message.is_none() {
                if let Some(request) = &mut self.pending_home_panel {
                    request.approved = true;
                    approved_home_request = true;
                }
            }
        }
        if modal.inner.is_some() || modal.should_close() {
            self.trust_candidate = None;
            if !approved_home_request {
                self.pending_home_panel = None;
            }
            self.trust_focus.restore(context);
        }
    }

    fn refresh_file_panel(&mut self, panel: FilePanel) {
        let root = self.project.clone();
        match panel {
            FilePanel::Browse => self.file_tree = self.workspace.browse(root).err().map(Err),
            FilePanel::Changes => self.changed_files = self.workspace.review(root).err().map(Err),
        }
    }

    fn toggle_file_panel(&mut self, panel: FilePanel) {
        if self.file_panel == Some(panel) {
            self.file_panel = None;
        } else {
            self.file_panel = Some(panel);
            self.refresh_file_panel(panel);
        }
    }

    fn show_file_tree(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Repository files");
            if ui.button("Refresh").clicked() {
                self.refresh_file_panel(FilePanel::Browse);
            }
        });
        ui.separator();

        match &self.file_tree {
            None => {
                ui.label("Reading repository files…");
            }
            Some(Err(error)) => {
                ui.label(error);
            }
            Some(Ok(tree)) => {
                if let Some(path) = tree.show(ui) {
                    self.open_file(&path, OpenSource::Browse);
                }
            }
        }
    }

    fn show_changed_files(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Changed files");
            if ui.button("Refresh").clicked() {
                self.refresh_file_panel(FilePanel::Changes);
            }
        });
        ui.separator();

        let selected = draw_changed_files(ui, self.changed_files.as_ref());
        if let Some(path) = selected {
            self.open_file(&path, OpenSource::Review);
        }
    }

    fn show_terminal(&mut self, ui: &mut egui::Ui) {
        let terminal_in_secondary = self.terminal_in_secondary_window();
        let focus_terminal = self
            .focus_terminal_in
            .take_if(|id| *id == egui::ViewportId::ROOT)
            .is_some();
        ui.horizontal_wrapped(|ui| {
            let terminal_label = ui.label(RichText::new("Terminal").strong().size(15.0));
            if let Some(terminal) = self.terminals.get_mut(&self.project) {
                ui.label(&terminal.label);
                let exited = if let Some(status) = terminal.exit_status() {
                    ui.label(status.to_string());
                    true
                } else {
                    if let Some(pid) = terminal.process_id() {
                        ui.label(format!("PID {pid}"));
                    }
                    if !terminal_in_secondary {
                        ui.label("F6 to leave terminal focus");
                    }
                    false
                };
                let action = if exited {
                    "Close session"
                } else {
                    "Stop session"
                };
                let close = ui.button(action);
                if exited && focus_terminal {
                    close.request_focus();
                }
                if close.clicked() {
                    self.terminals.remove(&self.project);
                    if self.detached_terminal.as_ref() == Some(&self.project) {
                        self.detached_terminal = None;
                    }
                    return;
                }
                if self.detached_terminal.as_ref() == Some(&self.project) {
                    if ui.button("Focus terminal window").clicked() {
                        ui.ctx().send_viewport_cmd_to(
                            terminal_viewport(&self.project),
                            egui::ViewportCommand::Focus,
                        );
                    }
                } else if self
                    .project_window
                    .as_ref()
                    .is_some_and(|window| window.root == self.project)
                {
                    if ui.button("Focus project window").clicked() {
                        if let Some(window) = &self.project_window {
                            ui.ctx().send_viewport_cmd_to(
                                window.viewport(),
                                egui::ViewportCommand::Focus,
                            );
                        }
                    }
                } else if self.detached_terminal.is_none()
                    && self.project_window.is_none()
                    && !exited
                    && ui.button("Detach terminal").clicked()
                {
                    self.detached_terminal = Some(self.project.clone());
                }
                if let Some(rules) = &mut terminal.rules {
                    rules.show(ui);
                }
                return;
            }

            let provider_picker = egui::ComboBox::from_id_salt("terminal-provider")
                .selected_text(terminal_provider_name(self.launch_assistant))
                .show_ui(ui, |ui| {
                    for provider in [None, Some(Assistant::Codex), Some(Assistant::ClaudeCode)] {
                        if ui
                            .selectable_value(
                                &mut self.launch_assistant,
                                provider,
                                terminal_provider_name(provider),
                            )
                            .clicked()
                        {
                            ui.close();
                            return true;
                        }
                    }
                    false
                });
            if provider_picker.inner == Some(true) {
                provider_picker.response.request_focus();
            }
            if cfg!(target_os = "linux") {
                ui.ctx()
                    .accesskit_node_builder(provider_picker.response.id, |node| {
                        node.set_label(format!(
                            "Terminal: {}",
                            terminal_provider_name(self.launch_assistant)
                        ));
                    });
            } else {
                provider_picker.response.labelled_by(terminal_label.id);
            }
            if self.launch_assistant.is_some() {
                let model_label = ui.label("Model");
                ui.add(
                    TextEdit::singleline(&mut self.model)
                        .hint_text("Provider default")
                        .desired_width(155.0),
                )
                .labelled_by(model_label.id);
                ui.checkbox(&mut self.resume_assistant, "Resume");
                if self.resume_assistant {
                    let session = ui
                        .add(
                            TextEdit::singleline(&mut self.resume_session)
                                .hint_text("Session ID or name")
                                .desired_width(145.0),
                        )
                        .on_hover_text("Leave blank to open the provider's session picker.");
                    ui.ctx().accesskit_node_builder(session.id, |node| {
                        node.set_label("Session ID or name");
                    });
                }
            }
            if ui
                .add_enabled(
                    self.terminals.len() < MAX_OPEN_TERMINALS,
                    egui::Button::new(
                        if self.resume_assistant && self.launch_assistant.is_some() {
                            if self.resume_session.trim().is_empty() {
                                "Open picker"
                            } else {
                                "Resume session"
                            }
                        } else {
                            "Start session"
                        },
                    ),
                )
                .on_disabled_hover_text("Stop a session in another repository to open one here.")
                .clicked()
            {
                let model = self.model.trim();
                let model = (!model.is_empty()).then_some(model);
                let context = ui.ctx().clone();
                let result = match self.launch_assistant {
                    None => Terminal::start(&self.project, context),
                    Some(assistant) => {
                        let name = self.resume_session.trim();
                        let mode = if !self.resume_assistant {
                            SessionMode::New
                        } else if name.is_empty() {
                            SessionMode::ResumePicker
                        } else {
                            SessionMode::Resume(name)
                        };
                        Terminal::start_agent(assistant, &self.project, model, mode, context)
                    }
                };
                match result {
                    Ok(terminal) => {
                        self.terminals.insert(self.project.clone(), terminal);
                        self.resume_assistant = false;
                        self.resume_session.clear();
                        self.message = self
                            .launch_assistant
                            .and_then(|assistant| self.workspace.record_assistant(assistant).err());
                    }
                    Err(error) => self.message = Some(error),
                }
            }
            if ui.button("Assistant availability").clicked() {
                self.assistant_status.open(ui.ctx(), &self.project);
            }
        });
        self.terminal_focused = false;
        if !self.terminal_in_secondary_window() {
            if let Some(terminal) = self.terminals.get(&self.project) {
                draw_terminal(
                    ui,
                    terminal,
                    &mut self.terminal_focused,
                    &mut self.message,
                    focus_terminal,
                );
            }
        }
    }

    fn open_home_session(&mut self, ui: &egui::Ui, repository: PathBuf, trigger: egui::Id) {
        let viewport = if self.detached_terminal.as_ref() == Some(&repository) {
            terminal_viewport(&repository)
        } else if let Some(window) = self
            .project_window
            .as_ref()
            .filter(|window| window.root == repository)
        {
            window.viewport()
        } else {
            let switching = repository != self.project;
            if !self.select_repository(repository) {
                return;
            }
            if switching && self.approved_repositories.contains(&self.project) {
                self.message = self.workspace.inspect(self.project.clone()).err();
            }
            ui.memory_mut(|memory| memory.surrender_focus(trigger));
            egui::ViewportId::ROOT
        };
        if viewport != egui::ViewportId::ROOT {
            ui.ctx()
                .send_viewport_cmd_to(viewport, egui::ViewportCommand::Focus);
        }
        self.focus_terminal_in = Some(viewport);
        ui.ctx().request_repaint_of(viewport);
    }

    fn terminal_in_secondary_window(&self) -> bool {
        self.detached_terminal.as_ref() == Some(&self.project)
            || self
                .project_window
                .as_ref()
                .is_some_and(|window| window.root == self.project)
    }

    fn show_project_window(&mut self, context: &egui::Context) {
        let Some(window) = &mut self.project_window else {
            return;
        };
        let title = window.root.file_name().unwrap_or(window.root.as_os_str());
        let viewport = window.viewport();
        let focus_terminal = self
            .focus_terminal_in
            .take_if(|id| *id == viewport)
            .is_some();
        let (close, action) = context.show_viewport_immediate(
            viewport,
            egui::ViewportBuilder::default()
                .with_title(format!("Arc Project · {}", title.to_string_lossy()))
                .with_inner_size([900.0, 620.0])
                .with_min_inner_size([570.0, 400.0]),
            |ui, class| {
                let native_close = class != egui::ViewportClass::EmbeddedWindow
                    && ui.input(|input| input.viewport().close_requested());
                window.show(
                    ui,
                    &self.workspace,
                    self.terminals.get(&window.root),
                    self.terminals.len() < MAX_OPEN_TERMINALS,
                    native_close,
                    focus_terminal,
                )
            },
        );
        if close {
            self.project_window = None;
            context.request_repaint();
        } else if let Some(action) = action {
            match action {
                SessionAction::Start => match Terminal::start(&window.root, context.clone()) {
                    Ok(terminal) => {
                        self.terminals.insert(window.root.clone(), terminal);
                    }
                    Err(error) => window.message = Some(error),
                },
                SessionAction::Stop => {
                    self.terminals.remove(&window.root);
                }
            }
            context.request_repaint();
        }
    }

    fn show_detached_terminal(&mut self, context: &egui::Context) {
        let Some(repository) = self.detached_terminal.as_ref() else {
            return;
        };
        let Some(terminal) = self.terminals.get(repository) else {
            self.detached_terminal = None;
            return;
        };
        let title = repository.file_name().unwrap_or(repository.as_os_str());
        let viewport = terminal_viewport(repository);
        let focus_terminal = self
            .focus_terminal_in
            .take_if(|id| *id == viewport)
            .is_some();
        let close = context.show_viewport_immediate(
            viewport,
            egui::ViewportBuilder::default()
                .with_title(format!("Arc Terminal · {}", title.to_string_lossy()))
                .with_inner_size([840.0, 420.0])
                .with_min_inner_size([400.0, 200.0]),
            |ui, class| {
                let mut dock = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label(&terminal.label);
                    if let Some(status) = terminal.exit_status() {
                        ui.label(status.to_string());
                    } else {
                        ui.label("F6 to leave terminal focus");
                    }
                    let return_button = ui.button("Return terminal to main window");
                    if focus_terminal && terminal.exit_status().is_some() {
                        return_button.request_focus();
                    }
                    dock = return_button.clicked();
                });
                if dock
                    || (class != egui::ViewportClass::EmbeddedWindow
                        && ui.input(|input| input.viewport().close_requested()))
                {
                    return true;
                }
                let mut focused = false;
                let mut message = None;
                draw_terminal(ui, terminal, &mut focused, &mut message, focus_terminal);
                if let Some(message) = message {
                    self.message = Some(message);
                }
                false
            },
        );
        if close {
            self.detached_terminal = None;
            context.request_repaint();
        }
    }
}

fn terminal_provider_name(provider: Option<Assistant>) -> &'static str {
    match provider {
        None => "Shell",
        Some(Assistant::Codex) => "Codex",
        Some(Assistant::ClaudeCode) => "Claude Code",
    }
}

fn terminal_viewport(repository: &Path) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("arc-terminal", repository))
}

fn draw_terminal(
    ui: &mut egui::Ui,
    terminal: &Terminal,
    focused: &mut bool,
    message: &mut Option<String>,
    focus_terminal: bool,
) {
    ui.add_space(6.0);
    let height = ui.available_height().max(80.0);
    egui::ScrollArea::both()
        .id_salt("terminal-output")
        .max_height(height)
        .show(ui, |ui| {
            let screen = terminal.screen();
            let galley = ui.painter().layout_no_wrap(
                screen.clone(),
                egui::TextStyle::Monospace.resolve(ui.style()),
                ui.visuals().text_color(),
            );
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(
                    ui.available_width().max(galley.size().x + 24.0),
                    height.max(galley.size().y + 20.0),
                ),
                egui::Sense::click(),
            );
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &screen));
            ui.painter().rect_filled(rect, 4, theme::CANVAS);
            ui.painter().galley(
                rect.left_top() + egui::vec2(12.0, 10.0),
                galley,
                ui.visuals().text_color(),
            );
            if (focus_terminal || response.clicked()) && terminal.exit_status().is_none() {
                response.request_focus();
            }
            if terminal.exit_status().is_some() {
                response.surrender_focus();
            }
            *focused = response.has_focus() && terminal.exit_status().is_none();
            if *focused {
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
                    egui::Stroke::new(2.0_f32, theme::FOCUS),
                    egui::StrokeKind::Inside,
                );
                if ui.input(|input| input.key_pressed(egui::Key::F6)) {
                    response.surrender_focus();
                    *focused = false;
                    return;
                }
                let result = ui.input(|input| terminal.input(&input.events));
                if let Err(error) = result {
                    *message = Some(error);
                }
            }
        });
}

fn draw_changed_files(
    ui: &mut egui::Ui,
    result: Option<&Result<Arc<[ChangedFile]>, String>>,
) -> Option<PathBuf> {
    let Some(result) = result else {
        ui.label("Reading Git status…");
        return None;
    };
    let files = match result {
        Ok(files) if files.is_empty() => {
            ui.label("No local changes");
            return None;
        }
        Ok(files) => files,
        Err(error) => {
            ui.label(error);
            return None;
        }
    };

    let mut selected = None;
    egui::ScrollArea::vertical().show(ui, |ui| {
        for file in files.iter() {
            let path = file.path.to_string_lossy();
            let deleted = file.worktree_status == b'D'
                || (file.index_status == b'D' && file.worktree_status == b' ');
            let status = match (file.index_status, file.worktree_status) {
                _ if deleted => "Deleted",
                (b'?', b'?') => "Untracked",
                (b' ', _) => "Unstaged",
                (_, b' ') => "Staged",
                _ => "Index and working tree",
            };
            let response = ui
                .add_enabled(
                    !deleted,
                    egui::Button::new(format!("{status} · {path}")).truncate(),
                )
                .on_hover_text(path.as_ref())
                .on_disabled_hover_text(path.as_ref());
            if response.clicked() {
                selected = Some(file.path.clone());
            }
        }
    });
    selected
}

impl eframe::App for ArcDesktop {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let context = ui.ctx().clone();
        self.update_workspace(&context);
        self.background_diff.collect(&mut self.diff);
        if !self.confirm_close && self.trust_candidate.is_none() {
            self.trust_focus.restore_when_closed(&context);
            self.close_focus.restore_when_closed(&context);
        }
        for terminal in self.terminals.values_mut() {
            if let Err(error) = terminal.update_process_status(&context) {
                self.message = Some(format!("Could not read the session status. {error}"));
            }
        }
        self.handle_window_close(&context);
        let find_requested = self.view == WorkspaceView::Review
            && self.document.is_some()
            && !self.terminal_focused
            && !self.confirm_close
            && context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        if !self.terminal_focused
            && context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S))
        {
            self.save();
        }
        egui::Panel::top("workspace")
            .frame(theme::chrome())
            .show_inside(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Arc").strong().size(23.0).color(theme::FOCUS));
                    ui.separator();
                    if ui
                        .selectable_value(&mut self.view, WorkspaceView::Home, "Home")
                        .changed()
                    {
                        if let Err(error) = self.workspace.load_verification_attention() {
                            self.verification_attention = Some(Err(error));
                        }
                    }
                    ui.selectable_value(&mut self.view, WorkspaceView::Review, "Review");
                    if ui
                        .selectable_value(&mut self.view, WorkspaceView::Decisions, "Decisions")
                        .changed()
                    {
                        self.decisions.refresh(&self.workspace);
                    }
                    ui.separator();
                    if ui
                        .selectable_value(
                            &mut self.view,
                            WorkspaceView::Verification,
                            "Verification",
                        )
                        .changed()
                        && self.approved_repositories.contains(&self.project)
                    {
                        self.verification.refresh(&self.project, &self.workspace);
                    }
                    ui.selectable_value(&mut self.view, WorkspaceView::Prometheus, "Prometheus");
                    let integration = match self.view {
                        WorkspaceView::RemoteReview => {
                            RichText::new("Remote review").color(theme::FOCUS)
                        }
                        WorkspaceView::Jira => RichText::new("Jira").color(theme::FOCUS),
                        _ => RichText::new("Integrations"),
                    };
                    let integration_id = "workspace-integrations";
                    let menu_state = ui.make_persistent_id("integration-menu-open");
                    let was_open =
                        ui.data_mut(|data| data.get_temp::<bool>(menu_state).unwrap_or_default());
                    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    let integration_picker = egui::ComboBox::from_id_salt(integration_id)
                        .selected_text(integration)
                        .width(105.0)
                        .show_ui(ui, |ui| {
                            for (view, label) in [
                                (WorkspaceView::RemoteReview, "Remote review"),
                                (WorkspaceView::Jira, "Jira"),
                            ] {
                                if ui.selectable_value(&mut self.view, view, label).clicked() {
                                    ui.close();
                                    return true;
                                }
                            }
                            false
                        });
                    let open = integration_picker.inner.is_some();
                    ui.data_mut(|data| data.insert_temp(menu_state, open));
                    if integration_picker.inner == Some(true) || (was_open && escape) {
                        integration_picker.response.request_focus();
                    }
                    ui.ctx()
                        .accesskit_node_builder(integration_picker.response.id, |node| {
                            node.set_label(match self.view {
                                WorkspaceView::RemoteReview => "Integrations: Remote review",
                                WorkspaceView::Jira => "Integrations: Jira",
                                _ => "Integrations",
                            });
                        });
                    if ui.max_rect().width() < 740.0 {
                        ui.end_row();
                    } else {
                        ui.separator();
                    }
                    let mut selected = None;
                    let project_name = self
                        .project
                        .file_name()
                        .unwrap_or(self.project.as_os_str())
                        .to_string_lossy();
                    let repository_picker = egui::ComboBox::from_id_salt("repositories")
                        .selected_text(project_name.as_ref())
                        .width(160.0)
                        .show_ui(ui, |ui| {
                            for repository in &self.repositories {
                                if ui
                                    .selectable_label(
                                        repository == &self.project,
                                        repository.display().to_string(),
                                    )
                                    .clicked()
                                {
                                    selected = Some(repository.clone());
                                    ui.close();
                                    break;
                                }
                            }
                        });
                    if let Some(repository) = selected {
                        repository_picker.response.request_focus();
                        if self.select_repository(repository)
                            && self.approved_repositories.contains(&self.project)
                        {
                            self.message = self.workspace.inspect(self.project.clone()).err();
                        }
                    }
                    ui.ctx()
                        .accesskit_node_builder(repository_picker.response.id, |node| {
                            if cfg!(target_os = "linux") {
                                // Orca's focused combo-box announcement uses the accessible name.
                                let project_name = self
                                    .project
                                    .file_name()
                                    .unwrap_or(self.project.as_os_str())
                                    .to_string_lossy();
                                node.set_label(format!("Project repository: {project_name}"));
                            } else {
                                node.set_label("Project repository");
                            }
                        });
                    if let Some(status) = &self.repository_status {
                        let branch = status.branch.as_deref().unwrap_or("Detached HEAD");
                        let state = if status.dirty { "Changes" } else { "Clean" };
                        ui.monospace(format!("{branch} · {state}"));
                        if let Some(upstream) = &status.upstream {
                            ui.label(format!("Upstream {upstream}"));
                        } else if status.branch.is_some() && ui.max_rect().width() >= 760.0 {
                            ui.add(
                                egui::Label::new("No upstream")
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let repository_label = ui.label("Repository");
                    ui.add(
                        TextEdit::singleline(&mut self.repository_path)
                            .hint_text("Local Git repository path")
                            .desired_width(260.0),
                    )
                    .labelled_by(repository_label.id);
                    let attach = ui.add_enabled(
                        !self.repository_path.trim().is_empty(),
                        egui::Button::new("Attach"),
                    );
                    if attach.clicked() {
                        let path = self.project.join(self.repository_path.trim());
                        self.trust_focus.previous = Some(attach.id);
                        self.message = self.workspace.attach(path).err();
                    }
                    if self.approved_repositories.contains(&self.project) {
                        if ui.button("Refresh Git").clicked() {
                            self.message = self.workspace.inspect(self.project.clone()).err();
                        }
                        if self.project_window.is_none()
                            && self.detached_terminal.is_none()
                            && ui.button("Open project window").clicked()
                        {
                            self.project_window = Some(ProjectWindow::new(
                                self.project.clone(),
                                &self.workspace,
                                &context,
                            ));
                        }
                    } else if self.repositories.contains(&self.project) {
                        let trust = ui.button("Trust repository");
                        if trust.clicked() {
                            self.trust_focus.previous = Some(trust.id);
                            self.message = self.workspace.request_trust(self.project.clone()).err();
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let file_label = ui.label("File");
                    ui.add(
                        TextEdit::singleline(&mut self.path)
                            .hint_text("Path relative to the workspace")
                            .desired_width(360.0),
                    )
                    .labelled_by(file_label.id);
                    if ui.button("Open").clicked() {
                        self.open();
                    }
                    let dirty = self.document.as_ref().is_some_and(Document::dirty);
                    if ui.add_enabled(dirty, egui::Button::new("Save")).clicked() {
                        self.save();
                    }
                    let trusted = self.approved_repositories.contains(&self.project);
                    ui.add_enabled_ui(trusted, |ui| {
                        for (panel, label) in [
                            (FilePanel::Browse, "Files"),
                            (FilePanel::Changes, "Changed files"),
                        ] {
                            if ui
                                .selectable_label(self.file_panel == Some(panel), label)
                                .clicked()
                            {
                                self.toggle_file_panel(panel);
                            }
                        }
                    })
                    .response
                    .on_disabled_hover_text(
                        "Trust an attached repository to browse its Git files.",
                    );
                });
                if let Some(message) = &self.message {
                    ui.colored_label(Color32::from_rgb(247, 170, 141), message);
                }
                ui.add_space(5.0);
            });
        let terminal_panel =
            if self.terminals.contains_key(&self.project) && !self.terminal_in_secondary_window() {
                let max_height = (ui.available_height() * 0.45).max(152.0);
                egui::Panel::bottom("terminal-open")
                    .resizable(true)
                    .default_size(222.0)
                    .min_size(152.0)
                    .max_size(max_height)
            } else {
                egui::Panel::bottom("terminal-closed").resizable(false)
            };
        terminal_panel
            .frame(theme::chrome())
            .show_inside(ui, |ui| self.show_terminal(ui));
        if let Some(panel) = self
            .file_panel
            .filter(|_| self.approved_repositories.contains(&self.project))
        {
            let max_width = (ui.available_width() * 0.29).clamp(170.0, 360.0);
            egui::Panel::left("repository-files")
                .frame(theme::chrome())
                .default_size(225.0)
                .size_range(145.0..=max_width)
                .resizable(true)
                .show_inside(ui, |ui| match panel {
                    FilePanel::Browse => self.show_file_tree(ui),
                    FilePanel::Changes => self.show_changed_files(ui),
                });
        }
        egui::CentralPanel::default()
            .frame(theme::content())
            .show_inside(ui, |ui| {
                if self.view == WorkspaceView::Prometheus {
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut self.show_prometheus_preflight, false, "Reports");
                        ui.selectable_value(
                            &mut self.show_prometheus_preflight,
                            true,
                            "Validate specification",
                        );
                    });
                    ui.separator();
                    if self.show_prometheus_preflight {
                        let project = self
                            .approved_repositories
                            .contains(&self.project)
                            .then_some(self.project.as_path());
                        let commit = self
                            .repository_status
                            .as_ref()
                            .filter(|status| Some(status.root.as_path()) == project)
                            .and_then(|status| status.head.as_deref());
                        let report = egui::ScrollArea::vertical()
                            .id_salt("prometheus-preflight")
                            .show(ui, |ui| self.prometheus_preflight.show(ui, project, commit))
                            .inner;
                        if let Some(report) = report {
                            self.prometheus_report.show_completed_run(report);
                            self.show_prometheus_preflight = false;
                            ui.ctx().request_repaint();
                        }
                        return;
                    }
                    let status = self.repository_status.as_ref().filter(|status| {
                        status.root == self.project && self.repositories.contains(&self.project)
                    });
                    if self.prometheus_report.show(ui, status) {
                        self.view = WorkspaceView::Review;
                        self.file_panel = Some(FilePanel::Changes);
                        self.refresh_file_panel(FilePanel::Changes);
                        ui.ctx().request_repaint();
                    }
                } else if self.view == WorkspaceView::Jira {
                    let branch = self
                        .repository_status
                        .as_ref()
                        .and_then(|status| status.branch.as_deref());
                    self.jira_issue.show(ui, branch, &self.workspace);
                } else if self.view == WorkspaceView::RemoteReview {
                    let root = self
                        .approved_repositories
                        .contains(&self.project)
                        .then_some(self.project.as_path());
                    self.remote_review
                        .show(ui, root, self.repository_status.as_ref());
                } else if self.view == WorkspaceView::Verification {
                    let source = self
                        .approved_repositories
                        .contains(&self.project)
                        .then_some(self.project.as_path());
                    let unsaved = self.document.as_ref().is_some_and(Document::dirty);
                    self.verification.show(ui, source, unsaved, &self.workspace);
                } else if self.view == WorkspaceView::Decisions {
                    let source = self
                        .repositories
                        .contains(&self.project)
                        .then_some(self.project.as_path());
                    self.decisions.show(ui, source, &self.workspace);
                } else if self.view == WorkspaceView::Home {
                    let action = egui::ScrollArea::vertical()
                        .id_salt("workspace-home")
                        .show(ui, |ui| {
                            if let Some(key) = self.jira_issue.linked_key() {
                                if ui.button(format!("Linked Jira issue · {key}")).clicked() {
                                    self.view = WorkspaceView::Jira;
                                }
                            }
                            home::show(
                                ui,
                                &self.repositories,
                                &self.project,
                                &self.terminals,
                                self.activity.as_ref(),
                                &mut self.calendar_selection,
                                self.verification_attention.as_ref(),
                            )
                        })
                        .inner;
                    match action {
                        Some(home::Action::ViewCheck(repository)) => {
                            if self.select_repository(repository) {
                                self.view = WorkspaceView::Verification;
                                self.verification.refresh(&self.project, &self.workspace);
                            }
                        }
                        Some(home::Action::OpenProject {
                            repository,
                            panel,
                            trigger,
                        }) => {
                            if self.approved_repositories.contains(&repository) {
                                let switching = repository != self.project;
                                if self.select_repository(repository) {
                                    ui.memory_mut(|memory| memory.surrender_focus(trigger));
                                    self.view = WorkspaceView::Review;
                                    self.file_panel = Some(panel);
                                    self.refresh_file_panel(panel);
                                    if switching {
                                        self.message =
                                            self.workspace.inspect(self.project.clone()).err();
                                    }
                                }
                            } else if repository != self.project
                                && self.document.as_ref().is_some_and(Document::dirty)
                            {
                                self.message = Some(
                                    "Save your changes before switching repositories.".to_owned(),
                                );
                            } else {
                                self.trust_focus.previous = Some(trigger);
                                self.message =
                                    self.workspace.request_trust(repository.clone()).err();
                                self.pending_home_panel =
                                    self.message.is_none().then_some(HomeProjectRequest {
                                        repository,
                                        panel,
                                        approved: false,
                                    });
                            }
                        }
                        Some(home::Action::OpenSession {
                            repository,
                            trigger,
                        }) => {
                            self.open_home_session(ui, repository, trigger);
                        }
                        None => {}
                    }
                } else if let Some(document) = &mut self.document {
                    let mut changed = false;
                    let mut compare = false;
                    let mut clear_comparison = false;
                    let mut save_over_disk = false;
                    ui.columns(2, |panes| {
                        let filename = document
                            .path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy();
                        panes[0].heading(filename.as_ref());
                        if document.dirty() {
                            panes[0].label("Unsaved changes");
                        }
                        let found = self
                            .find
                            .show(&mut panes[0], &document.text, find_requested);
                        let syntax = self.syntax.update(&context, &document.path, &document.text);
                        egui::ScrollArea::both()
                            .id_salt("editor")
                            .show(&mut panes[0], |ui| {
                                let reveal =
                                    found.as_ref().filter(|found| found.reveal).map(|found| {
                                        document.text[..found.range.start].chars().count()
                                    });
                                let mut layout =
                                    |ui: &egui::Ui, text: &dyn egui::TextBuffer, width| {
                                        syntax::layout(
                                            ui,
                                            text.as_str(),
                                            width,
                                            syntax,
                                            found.as_ref().map(|found| &found.range),
                                        )
                                    };
                                let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
                                let rows =
                                    (ui.available_height() / row_height).clamp(4.0, 80.0) as usize;
                                let editor_id =
                                    ui.make_persistent_id(("document-editor", &document.path));
                                let editor = TextEdit::multiline(&mut document.text)
                                    .id(editor_id)
                                    .desired_rows(rows)
                                    .code_editor()
                                    .desired_width(f32::INFINITY);
                                let output = if found.is_some() || syntax.is_some() {
                                    editor.layouter(&mut layout).show(ui)
                                } else {
                                    editor.show(ui)
                                };
                                ui.ctx().accesskit_node_builder(output.response.id, |node| {
                                    node.set_label(format!("Editor: {filename}"));
                                });
                                changed = output.response.changed();
                                if let Some(index) = reveal {
                                    let cursor = egui::text::CCursor::new(index);
                                    let row = output.galley.pos_from_cursor(cursor);
                                    ui.scroll_to_rect(
                                        row.translate(output.galley_pos.to_vec2()),
                                        None,
                                    );
                                }
                            });
                        panes[1].heading("Diff");
                        panes[1].horizontal_wrapped(|ui| {
                            let label = if self.disk_comparison.is_some() {
                                "Refresh disk"
                            } else {
                                "Compare with disk"
                            };
                            compare = ui
                                .add_enabled(
                                    !matches!(
                                        self.disk_comparison,
                                        Some(DiskComparison::Loading(_))
                                    ),
                                    egui::Button::new(label),
                                )
                                .clicked();
                            if self.disk_comparison.is_some() {
                                clear_comparison = ui.button("Return to review diff").clicked();
                            }
                        });
                        match &self.disk_comparison {
                            Some(DiskComparison::Ready(disk)) => {
                                panes[1].strong("Changes against the disk snapshot");
                                if document.dirty() && *disk != document.saved {
                                    save_over_disk = panes[1]
                                        .horizontal(|ui| {
                                            ui.button("Save over compared version").clicked()
                                        })
                                        .inner;
                                }
                            }
                            Some(DiskComparison::Loading(_)) => {
                                panes[1].label("Reading the file on disk…");
                                return;
                            }
                            Some(DiskComparison::Unavailable(error)) => {
                                panes[1].label(format!("Could not compare with disk. {error}"));
                            }
                            None => {}
                        }
                        if !matches!(self.disk_comparison, Some(DiskComparison::Ready(_))) {
                            match &self.diff_base {
                                DiffBase::Opening => {
                                    panes[1].strong("Changes since opening");
                                }
                                DiffBase::Loading => {
                                    panes[1].label("Reading Git revision…");
                                    return;
                                }
                                DiffBase::Revision(Some(revision)) => {
                                    panes[1].horizontal_wrapped(|ui| {
                                        ui.strong("Changes against commit");
                                        ui.monospace(&revision[..12]).on_hover_text(revision);
                                    });
                                }
                                DiffBase::Revision(None) => {
                                    panes[1].strong("Changes against empty history");
                                }
                                DiffBase::Unavailable(error) => {
                                    panes[1].strong("Changes since opening");
                                    panes[1].label(format!("Git base unavailable. {error}"));
                                }
                            }
                        }
                        if self.background_diff.pending() {
                            panes[1].label("Updating diff…");
                        } else {
                            diff_view::show(&mut panes[1], &document.path, &self.diff);
                        }
                    });
                    if save_over_disk {
                        if let Some(DiskComparison::Ready(disk)) = &self.disk_comparison {
                            self.message = document
                                .save_over_snapshot(disk)
                                .err()
                                .map(|error| error.to_string());
                            if self.message.is_none() {
                                self.disk_comparison = None;
                            }
                            self.update_diff();
                        }
                    } else if compare {
                        self.compare_disk();
                    } else if clear_comparison {
                        self.disk_comparison = None;
                        self.update_diff();
                    } else if changed {
                        self.update_diff();
                        context.request_repaint();
                    }
                } else {
                    ui.heading("Review a file");
                    ui.label("Open a text file to edit it and inspect your changes beside it.");
                }
            });
        self.assistant_status.show(&context, &self.project);
        if !self.confirm_close {
            self.show_repository_trust(&context);
        }
        self.show_project_window(&context);
        self.show_detached_terminal(&context);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let smoke_mode = args.next().and_then(|argument| match argument.to_str()? {
        "--smoke-launch" => Some(smoke::Mode::Launch),
        "--smoke-recover" => Some(smoke::Mode::Recover),
        _ => None,
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 700.0])
            .with_min_inner_size([670.0, 480.0]),
        ..Default::default()
    };
    if let Some(mode) = smoke_mode {
        let marker = args
            .next()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("The smoke check requires an absolute marker path")?;
        return smoke::launch(options, &marker, mode);
    }
    eframe::run_native(
        "Arc",
        options,
        Box::new(|creation| Ok(Box::new(ArcDesktop::new(&creation.egui_ctx, None)))),
    )?;
    Ok(())
}
