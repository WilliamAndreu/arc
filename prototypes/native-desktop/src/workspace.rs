use crate::file_tree::FileTree;
use crate::verification::VerificationSnapshot;
use arc_workspace::assistant::Assistant;
use arc_workspace::git::{self, ChangedFile, RepositoryStatus};
use arc_workspace::integrations::jira::IssueTarget;
use arc_workspace::storage::{SavedDecision, SavedVerification, WorkItemId, WorkItemStore};
use arc_workspace::WorkItem;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;

pub struct Workspace {
    commands: SyncSender<Request>,
    pub events: Receiver<Result<WorkspaceEvent, String>>,
}

pub enum WorkspaceEvent {
    Loaded(Vec<PathBuf>),
    Attached(RepositoryStatus),
    Inspected(RepositoryStatus),
    ChangedFiles(PathBuf, Result<Vec<ChangedFile>, String>),
    FileTree(PathBuf, Result<FileTree, String>),
    Activity(Box<[u32; 84]>),
    VerificationAttention(Result<Vec<SavedVerification>, String>),
    JiraLink(Result<Option<IssueTarget>, String>),
    Decisions(Result<Vec<SavedDecision>, String>),
    DecisionSaved(Result<(), String>),
    ReviewBase(u64, Result<ReviewBase, String>),
    DiskVersion(u64, Result<String, String>),
    VerificationLoaded(PathBuf, Result<VerificationSnapshot, String>),
    VerificationRecorded(PathBuf, Result<VerificationSnapshot, String>),
}

pub struct ReviewBase {
    pub revision: Option<String>,
    pub text: String,
}

enum Request {
    Attach(PathBuf),
    Inspect(PathBuf),
    Review(PathBuf),
    Browse(PathBuf),
    ReviewBase(u64, PathBuf, PathBuf),
    CompareDisk(u64, PathBuf),
    LoadVerification(PathBuf),
    RecordVerification {
        project: PathBuf,
        commit: String,
        summary: String,
        passed: bool,
    },
    RecordAssistant(Assistant),
    LoadVerificationAttention,
    SetJiraLink(Option<IssueTarget>),
    LoadDecisions,
    RecordDecision(PathBuf, String),
}

impl Workspace {
    pub fn start(context: egui::Context, data_directory: Option<PathBuf>) -> Self {
        let (commands, requests) = mpsc::sync_channel::<Request>(2);
        let (events, updates) = mpsc::channel();
        thread::spawn(move || {
            let mut notify = |event| {
                let result = events.send(event);
                context.request_repaint();
                result.is_ok()
            };
            if let Err(message) = run(requests, &mut notify, data_directory) {
                notify(Err(message));
            }
        });
        Self {
            commands,
            events: updates,
        }
    }

    pub fn attach(&self, path: PathBuf) -> Result<(), String> {
        self.send(Request::Attach(path))
    }

    pub fn inspect(&self, path: PathBuf) -> Result<(), String> {
        self.send(Request::Inspect(path))
    }

    pub fn review(&self, root: PathBuf) -> Result<(), String> {
        self.send(Request::Review(root))
    }

    pub fn browse(&self, root: PathBuf) -> Result<(), String> {
        self.send(Request::Browse(root))
    }

    pub fn review_base(&self, id: u64, root: PathBuf, path: PathBuf) -> Result<(), String> {
        self.send(Request::ReviewBase(id, root, path))
    }

    pub fn compare_disk(&self, id: u64, path: PathBuf) -> Result<(), String> {
        self.send(Request::CompareDisk(id, path))
    }

    pub fn load_verification(&self, project: PathBuf) -> Result<(), String> {
        self.send(Request::LoadVerification(project))
    }

    pub fn record_verification(
        &self,
        project: PathBuf,
        commit: String,
        summary: String,
        passed: bool,
    ) -> Result<(), String> {
        self.send(Request::RecordVerification {
            project,
            commit,
            summary,
            passed,
        })
    }

    pub fn record_assistant(&self, assistant: Assistant) -> Result<(), String> {
        self.send(Request::RecordAssistant(assistant))
    }

    pub fn load_verification_attention(&self) -> Result<(), String> {
        self.send(Request::LoadVerificationAttention)
    }

    pub fn set_jira_link(&self, target: Option<IssueTarget>) -> Result<(), String> {
        self.send(Request::SetJiraLink(target))
    }

    pub fn load_decisions(&self) -> Result<(), String> {
        self.send(Request::LoadDecisions)
    }

    pub fn record_decision(&self, source: PathBuf, text: String) -> Result<(), String> {
        self.send(Request::RecordDecision(source, text))
    }

    fn send(&self, request: Request) -> Result<(), String> {
        self.commands
            .try_send(request)
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => {
                    "Wait for the current workspace operation to finish.".to_owned()
                }
                mpsc::TrySendError::Disconnected(_) => {
                    "The workspace database is unavailable.".to_owned()
                }
            })
    }
}

fn run(
    requests: Receiver<Request>,
    notify: &mut impl FnMut(Result<WorkspaceEvent, String>) -> bool,
    data_directory: Option<PathBuf>,
) -> Result<(), String> {
    let folder = match data_directory {
        Some(folder) => folder,
        None => directories::ProjectDirs::from("dev", "Arc", "Arc")
            .ok_or_else(|| "Could not find the system application-data folder.".to_owned())?
            .data_local_dir()
            .to_path_buf(),
    };
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let mut store =
        WorkItemStore::open(&folder.join("workspace.db")).map_err(|error| error.to_string())?;
    let id = WorkItemId::new(1).expect("one is a valid ID");
    let initial = WorkItem::new("Local workspace").expect("title is non-empty");
    store
        .ensure(id, &initial)
        .map_err(|error| error.to_string())?;
    let item = store
        .load(id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "The workspace record could not be loaded.".to_owned())?;
    if !notify(Ok(WorkspaceEvent::Loaded(item.repositories().to_vec()))) {
        return Ok(());
    }
    if !notify(
        store
            .recent_assistant_starts(today())
            .map(|counts| WorkspaceEvent::Activity(Box::new(counts)))
            .map_err(|error| error.to_string()),
    ) {
        return Ok(());
    }
    if !notify(Ok(verification_attention(&store, id))) {
        return Ok(());
    }
    if !notify(Ok(WorkspaceEvent::JiraLink(
        store.jira_link(id).map_err(|error| error.to_string()),
    ))) {
        return Ok(());
    }
    for request in requests {
        let result = (|| {
            let (path, attach) = match request {
                Request::SetJiraLink(target) => {
                    let result = store
                        .set_jira_link(id, target.as_ref())
                        .map(|()| target)
                        .map_err(|error| error.to_string());
                    return Ok(WorkspaceEvent::JiraLink(result));
                }
                Request::LoadVerificationAttention => {
                    return Ok(verification_attention(&store, id))
                }
                Request::Attach(path) => (path, true),
                Request::Inspect(path) => (path, false),
                Request::Review(root) => {
                    let result = git::changed_files(&root).map_err(|error| error.to_string());
                    return Ok(WorkspaceEvent::ChangedFiles(root, result));
                }
                Request::Browse(root) => {
                    let result = git::repository_files(&root)
                        .map_err(|error| error.to_string())
                        .and_then(FileTree::from_paths);
                    return Ok(WorkspaceEvent::FileTree(root, result));
                }
                Request::LoadDecisions => {
                    return Ok(WorkspaceEvent::Decisions(
                        store
                            .recent_decisions(id)
                            .map_err(|error| error.to_string()),
                    ));
                }
                Request::RecordDecision(source, text) => {
                    return Ok(WorkspaceEvent::DecisionSaved(
                        store
                            .record_decision(id, &source, &text)
                            .map_err(|error| error.to_string()),
                    ));
                }
                Request::ReviewBase(id, root, path) => {
                    let result = read_review_base(&root, &path).map_err(|error| error.to_string());
                    return Ok(WorkspaceEvent::ReviewBase(id, result));
                }
                Request::CompareDisk(id, path) => {
                    let result =
                        crate::document::compare_disk(&path).map_err(|error| error.to_string());
                    return Ok(WorkspaceEvent::DiskVersion(id, result));
                }
                Request::LoadVerification(project) => {
                    let result = read_verification(&store, id, &project);
                    return Ok(WorkspaceEvent::VerificationLoaded(project, result));
                }
                Request::RecordVerification {
                    project,
                    commit,
                    summary,
                    passed,
                } => {
                    let result = (|| {
                        let status = git::inspect(&project).map_err(|error| error.to_string())?;
                        if status.head.as_deref() != Some(&commit) {
                            return Err(
                                "The commit changed. Refresh and verify the current revision."
                                    .to_owned(),
                            );
                        }
                        let latest = Some(
                            store
                                .record_verification(id, &status, &summary, passed)
                                .map_err(|error| error.to_string())?,
                        );
                        Ok(VerificationSnapshot { status, latest })
                    })();
                    return Ok(WorkspaceEvent::VerificationRecorded(project, result));
                }
                Request::RecordAssistant(provider) => {
                    store
                        .record_assistant_start(today(), provider)
                        .map_err(|error| error.to_string())?;
                    return store
                        .recent_assistant_starts(today())
                        .map(|counts| WorkspaceEvent::Activity(Box::new(counts)))
                        .map_err(|error| error.to_string());
                }
            };
            let status = git::inspect(&path).map_err(|error| error.to_string())?;
            if attach {
                store
                    .attach_repository(id, &status.root)
                    .map_err(|error| error.to_string())?;
                Ok(WorkspaceEvent::Attached(status))
            } else {
                Ok(WorkspaceEvent::Inspected(status))
            }
        })();
        if !notify(result) {
            break;
        }
    }
    Ok(())
}

fn verification_attention(store: &WorkItemStore, id: WorkItemId) -> WorkspaceEvent {
    WorkspaceEvent::VerificationAttention(
        store
            .verification_attention(id)
            .map_err(|error| error.to_string()),
    )
}

fn read_verification(
    store: &WorkItemStore,
    id: WorkItemId,
    root: &Path,
) -> Result<VerificationSnapshot, String> {
    let status = git::inspect(root).map_err(|error| error.to_string())?;
    let latest = store
        .latest_verification(id, &status.root)
        .map_err(|error| error.to_string())?;
    Ok(VerificationSnapshot { status, latest })
}

fn read_review_base(root: &Path, path: &Path) -> std::io::Result<ReviewBase> {
    let revision = git::inspect(root)?.head;
    let bytes = match &revision {
        Some(revision) => git::file_at_revision(root, revision, path)?.unwrap_or_default(),
        None => Vec::new(),
    };
    let text = crate::document::review_text(bytes)?;
    Ok(ReviewBase { revision, text })
}

fn today() -> i32 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    i32::try_from(now.as_secs() / 86_400).unwrap_or(i32::MAX)
}
