use arc_workspace::git::RepositoryStatus;
use arc_workspace::prometheus::{
    read_summary, ReviewSummary, RunStatus, RunSummary, SkillHash, TaskStatus, TaskSummary,
    Verdict, Verification,
};
use eframe::egui;
use std::fs::File;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

type ReportResult = Result<Arc<RunSummary>, String>;

#[derive(Default)]
pub struct PrometheusReport {
    path: String,
    pending: Option<Receiver<ReportResult>>,
    result: Option<ReportResult>,
    selected_task: Option<String>,
}

impl PrometheusReport {
    pub fn show_completed_run(&mut self, report: Arc<RunSummary>) {
        self.path.clear();
        self.pending = None;
        self.selected_task = None;
        self.result = Some(Ok(report));
    }

    pub fn show(&mut self, ui: &mut egui::Ui, project: Option<&RepositoryStatus>) -> bool {
        let mut open_project_changes = false;
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    self.result = Some(result);
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.result = Some(Err("The report could not be loaded.".to_owned()));
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => (),
            }
        }

        ui.heading("Prometheus");
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Report path");
            let path = ui
                .add_enabled(
                    self.pending.is_none(),
                    egui::TextEdit::singleline(&mut self.path)
                        .hint_text("Absolute path to a Prometheus JSON report")
                        .desired_width(325.0),
                )
                .labelled_by(label.id);
            let enter = path.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui
                .add_enabled(
                    self.pending.is_none() && !self.path.trim().is_empty(),
                    egui::Button::new("Open report"),
                )
                .clicked()
                || (enter && self.pending.is_none())
            {
                self.open(ui.ctx());
            }
        });

        if self.pending.is_some() {
            ui.label("Reading report…");
        } else if let Some(result) = &self.result {
            match result {
                Ok(report) => {
                    egui::ScrollArea::vertical()
                        .id_salt("prometheus-report-details")
                        .show(ui, |ui| {
                            ui.add_space(12.0);
                            ui.strong(match report.status {
                                RunStatus::CandidateReviewed => "Candidate reviewed",
                                RunStatus::Verified => "Verified",
                                RunStatus::Blocked => "Blocked",
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Base commit");
                                ui.monospace(&report.base_commit);
                            });
                            show_verification(ui, report.verification.as_ref(), &report.status);
                            ui.add_space(8.0);
                            if let Some(design) = &report.design {
                                show_review(ui, "Design review", design);
                            }
                            ui.horizontal_wrapped(|ui| {
                                let (message, matches) = project_base(project, &report.base_commit);
                                ui.label(message);
                                if matches && ui.button("Review local changes").clicked() {
                                    open_project_changes = true;
                                }
                            });
                            ui.separator();
                            show_run_tree(ui, report, &mut self.selected_task);
                        });
                }
                Err(error) => {
                    ui.label(error);
                }
            }
        }
        open_project_changes
    }

    fn open(&mut self, context: &egui::Context) {
        self.result = None;
        self.selected_task = None;
        let path = Path::new(self.path.trim());
        if !path.is_absolute() {
            self.result = Some(Err("Enter an absolute path to the report.".to_owned()));
            return;
        }
        let path = path.to_owned();
        let context = context.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("prometheus-report".to_owned())
            .spawn(move || {
                let result = read_report(&path);
                let _ = sender.send(result);
                context.request_repaint();
            });
        if worker.is_ok() {
            self.pending = Some(receiver);
        } else {
            self.result = Some(Err(
                "Arc could not start reading the report. Try again.".to_owned()
            ));
        }
    }
}

fn show_run_tree(ui: &mut egui::Ui, report: &RunSummary, selected_task: &mut Option<String>) {
    ui.add_space(8.0);
    ui.heading("Run tree");

    let tree = |ui: &mut egui::Ui, selected_task: &mut Option<String>| {
        let count = report.tasks.len();
        let noun = if count == 1 { "task" } else { "tasks" };
        egui::CollapsingHeader::new(format!("Prometheus run · {count} {noun}"))
            .id_salt("prometheus-run-branch")
            .default_open(true)
            .show(ui, |ui| {
                if report.tasks.is_empty() {
                    ui.label("No tasks were reviewed.");
                    return;
                }
                let row_height = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical()
                    .id_salt("prometheus-tasks")
                    .max_height(240.0)
                    .show_rows(ui, row_height, count, |ui, rows| {
                        for (name, task) in report.tasks.iter().skip(rows.start).take(rows.len()) {
                            ui.push_id(name, |ui| {
                                let row = format!("{name} · {}", task_status(&task.status));
                                let button = egui::Button::selectable(
                                    selected_task.as_ref() == Some(name),
                                    row.as_str(),
                                )
                                .truncate()
                                .min_size(egui::vec2(0.0, row_height));
                                if ui.add(button).on_hover_text(row).clicked() {
                                    *selected_task = Some(name.clone());
                                }
                            });
                        }
                    });
            });
    };
    let details = |ui: &mut egui::Ui, selected_task: &Option<String>| {
        if let Some((name, task)) = selected_task
            .as_ref()
            .and_then(|name| report.tasks.get_key_value(name))
        {
            show_attempts(ui, name, task);
        } else if !report.tasks.is_empty() {
            ui.label("Select a task to inspect its attempts and reviews.");
        }
    };
    if ui.available_width() >= 760.0 {
        ui.columns(2, |columns| {
            tree(&mut columns[0], selected_task);
            details(&mut columns[1], selected_task);
        });
    } else {
        tree(ui, selected_task);
        ui.add_space(8.0);
        details(ui, selected_task);
    }
}

fn task_status(status: &TaskStatus) -> &'static str {
    match status {
        TaskStatus::Reviewed => "Reviewed",
        TaskStatus::Blocked => "Blocked",
        TaskStatus::BlockedDependency => "Blocked by dependency",
    }
}

fn show_attempts(ui: &mut egui::Ui, name: &str, task: &TaskSummary) {
    ui.strong(format!("{name} · Attempts"));
    if task.attempts.is_empty() {
        ui.label("No attempts recorded.");
        return;
    }
    ui.push_id(name, |ui| {
        for (index, attempt) in task.attempts.iter().enumerate() {
            egui::CollapsingHeader::new(format!("Attempt {}", index + 1))
                .id_salt(index)
                .default_open(index + 1 == task.attempts.len())
                .show(ui, |ui| {
                    if attempt.failure_recorded {
                        ui.label("The engine recorded a failure for this attempt.");
                    }
                    if let Some(hash) = &attempt.implementation_skill_sha256 {
                        show_skill(ui, "Implementation skill", hash);
                    }
                    if let Some(review) = &attempt.review {
                        show_review(ui, "Candidate review", review);
                    }
                    if let Some(review) = &attempt.security_review {
                        show_review(ui, "Security review", review);
                    }
                    if attempt.implementation_skill_sha256.is_none()
                        && attempt.review.is_none()
                        && attempt.security_review.is_none()
                        && !attempt.failure_recorded
                    {
                        ui.label("No skill or review evidence recorded.");
                    }
                });
        }
    });
}

fn show_review(ui: &mut egui::Ui, label: &str, review: &ReviewSummary) {
    let verdict = match review.verdict {
        Verdict::Approved => "Approved",
        Verdict::ChangesRequested => "Changes requested",
    };
    ui.label(format!("{label} · {verdict}"));
    show_skill(ui, "Review skill", &review.skill_sha256);
    if !review.findings.is_empty() {
        let count = review.findings.len();
        let noun = if count == 1 { "finding" } else { "findings" };
        egui::CollapsingHeader::new(format!("{count} review {noun}"))
            .id_salt(label)
            .default_open(review.verdict == Verdict::ChangesRequested)
            .show(ui, |ui| {
                for (index, finding) in review.findings.iter().take(20).enumerate() {
                    let end = finding.char_indices().nth(2400).map(|(index, _)| index);
                    let excerpt = &finding[..end.unwrap_or(finding.len())];
                    ui.label(format!("{}. {excerpt}", index + 1));
                    if end.is_some() && ui.small_button("Copy full finding").clicked() {
                        ui.ctx().copy_text(finding.clone());
                    }
                    ui.add_space(4.0);
                }
                if count > 20 {
                    ui.label(format!("Showing the first 20 of {count} findings."));
                }
            });
    }
}

fn show_skill(ui: &mut egui::Ui, label: &str, hash: &SkillHash) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        let hash = hash.as_str();
        ui.monospace(&hash[..12]).on_hover_text(hash);
        if ui.small_button("Copy SHA-256").clicked() {
            ui.ctx().copy_text(hash.to_owned());
        }
    });
}

fn show_verification(ui: &mut egui::Ui, verification: Option<&Verification>, status: &RunStatus) {
    let Some(verification) = verification else {
        ui.label(if *status == RunStatus::Blocked {
            "Verification did not run"
        } else {
            "Verification pending"
        });
        return;
    };
    let verdict = if verification.passed {
        "Verification passed"
    } else {
        "Verification failed"
    };
    let Some(cases) = &verification.cases else {
        ui.label(verdict);
        return;
    };
    let passed = cases.iter().filter(|case| case.passed).count();
    egui::CollapsingHeader::new(format!("{verdict} · {passed}/{} cases passed", cases.len())).show(
        ui,
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("prometheus-verification-cases")
                .max_height(90.0)
                .show(ui, |ui| {
                    for case in cases {
                        let outcome = if case.passed { "Passed" } else { "Failed" };
                        ui.label(format!("Case {} · {outcome}", case.case));
                    }
                });
        },
    );
}

fn read_report(path: &Path) -> ReportResult {
    let report = path
        .metadata()
        .map_err(|error| format!("Could not find the report. {error}"))?;
    if !report.is_file() {
        return Err("Choose a regular Prometheus report file.".to_owned());
    }
    let file = File::open(path).map_err(|error| format!("Could not open the report. {error}"))?;
    read_summary(file)
        .map(Arc::new)
        .map_err(|error| format!("Could not read the Prometheus report. {error}"))
}

fn project_base(project: Option<&RepositoryStatus>, base: &str) -> (&'static str, bool) {
    match project {
        None => (
            "Select a project and refresh Git to compare its commit.",
            false,
        ),
        Some(project) => match project.head.as_deref() {
            Some(head) if head.eq_ignore_ascii_case(base) => {
                ("Project HEAD matches the report base.", true)
            }
            Some(_) => ("Project HEAD differs from the report base.", false),
            None => ("The selected project has no HEAD commit.", false),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_local_review_only_for_matching_project_head() {
        let mut project = RepositoryStatus {
            root: "project".into(),
            head: None,
            branch: Some("main".to_owned()),
            upstream: None,
            dirty: true,
        };
        let report_base = "ab".repeat(20);
        assert!(!project_base(None, &report_base).1);
        assert!(!project_base(Some(&project), &report_base).1);
        project.head = Some("cd".repeat(20));
        assert!(!project_base(Some(&project), &report_base).1);
        project.head = Some(report_base.to_uppercase());
        assert!(project_base(Some(&project), &report_base).1);
    }
}
