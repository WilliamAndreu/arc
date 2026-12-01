use crate::workspace::Workspace;
use arc_workspace::integrations::{
    jira::{IssueSnapshot, IssueTarget},
    jira_issue_key,
};
use eframe::egui;
use std::sync::mpsc::{self, Receiver};

type FetchResult = (IssueTarget, Result<IssueSnapshot, String>);

#[derive(Default)]
pub struct JiraIssue {
    site: String,
    project: String,
    key: String,
    pending: Option<Receiver<FetchResult>>,
    result: Option<(IssueTarget, IssueSnapshot)>,
    error: Option<String>,
    linked: Option<IssueTarget>,
    saving_link: bool,
    link_error: Option<String>,
}

impl JiraIssue {
    pub fn linked_key(&self) -> Option<&str> {
        self.linked.as_ref().map(IssueTarget::key)
    }

    pub fn link_updated(&mut self, result: Result<Option<IssueTarget>, String>) {
        self.saving_link = false;
        match result {
            Ok(target) => {
                if self.site.is_empty() && self.key.is_empty() {
                    if let Some(target) = &target {
                        self.site = target.site().to_owned();
                        self.key = target.key().to_owned();
                    }
                }
                self.linked = target;
                self.link_error = None;
            }
            Err(error) => self.link_error = Some(error),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, branch: Option<&str>, workspace: &Workspace) {
        if let Some(result) = self.pending.as_ref().map(Receiver::try_recv) {
            match result {
                Ok((target, fetched)) => {
                    self.pending = None;
                    match fetched {
                        Ok(issue) => self.result = Some((target, issue)),
                        Err(error) => self.error = Some(error),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.error = Some("Jira refresh interrupted.".to_owned());
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        ui.heading("Jira issue");
        ui.label("Look up an issue visible to public requests on a Jira Cloud site.");
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Site");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.site)
                            .hint_text("https://team.atlassian.net")
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    self.error = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Project key");
                ui.add(
                    egui::TextEdit::singleline(&mut self.project)
                        .hint_text("TEAM")
                        .desired_width(92.0),
                );
                if let Some(key) =
                    branch.and_then(|branch| jira_issue_key(branch, self.project.trim()))
                {
                    if ui.button(format!("Use {key} from branch")).clicked() {
                        self.key = key;
                        self.error = None;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Issue key");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.key)
                            .hint_text("TEAM-123")
                            .desired_width(123.0),
                    )
                    .changed()
                {
                    self.error = None;
                }
                if ui.button("Refresh from Jira").clicked() {
                    match IssueTarget::new(&self.site, &self.key) {
                        Ok(target) => self.refresh(ui.ctx(), target),
                        Err(error) => self.error = Some(error.to_string()),
                    }
                }
            });
        });
        if self.pending.is_some() {
            ui.label("Reading Jira…");
        }
        if let Some(error) = &self.error {
            ui.label(error);
        }
        ui.horizontal_wrapped(|ui| {
            let target = IssueTarget::new(&self.site, &self.key).ok();
            let can_link = target.is_some() && self.linked != target && !self.saving_link;
            if ui
                .add_enabled(can_link, egui::Button::new("Link to work item"))
                .clicked()
            {
                self.set_link(workspace, target);
            }
            if let Some(linked) = &self.linked {
                ui.label(format!("Linked issue · {}", linked.key()));
                if ui
                    .add_enabled(!self.saving_link, egui::Button::new("Unlink"))
                    .clicked()
                {
                    self.set_link(workspace, None);
                }
            }
        });
        if let Some(error) = &self.link_error {
            ui.label(error);
        }
        if let Some((target, issue)) = &self.result {
            if IssueTarget::new(&self.site, &self.key)
                .as_ref()
                .is_ok_and(|edited| edited == target)
            {
                ui.separator();
                ui.hyperlink_to(
                    format!("{} · {}", issue.key, issue.summary),
                    issue.url.as_str(),
                );
                ui.label(format!("Status · {}", issue.status));
                ui.label(format!(
                    "Priority · {}",
                    issue.priority.as_deref().unwrap_or("Unavailable")
                ));
                ui.label(format!(
                    "Assignee · {}",
                    issue.assignee.as_deref().unwrap_or("Unassigned")
                ));
                if let Some(updated) = &issue.updated {
                    ui.label(format!("Last updated in Jira · {updated}"));
                }
                let age = issue.fetched_at.elapsed().unwrap_or_default().as_secs();
                let state = if self.error.is_some() {
                    "Cached"
                } else {
                    "Fetched"
                };
                ui.label(format!("{state} {} seconds ago", age));
            }
        }
    }

    fn set_link(&mut self, workspace: &Workspace, target: Option<IssueTarget>) {
        self.link_error = workspace.set_jira_link(target).err();
        self.saving_link = self.link_error.is_none();
    }

    fn refresh(&mut self, context: &egui::Context, target: IssueTarget) {
        self.error = None;
        let context = context.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("jira-issue".to_owned())
            .spawn(move || {
                let result = target.clone().fetch().map_err(|error| error.to_string());
                let _ = sender.send((target, result));
                context.request_repaint();
            }) {
            Ok(_) => self.pending = Some(receiver),
            Err(_) => self.error = Some("Could not start the Jira request.".to_owned()),
        }
    }
}
