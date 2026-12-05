use crate::file_tree::FileTree;
use crate::verification::VerificationSnapshot;
use arc_workspace::assistant::Assistant;
use arc_workspace::git::{self, ChangedFile, RepositoryStatus};
use arc_workspace::integrations::jira::IssueTarget;
use arc_workspace::storage::{SavedDecision, SavedVerification, WorkItemId, WorkItemStore};
use arc_workspace::WorkItem;
use eframe::egui;
use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread;

pub struct Workspace {
    commands: SyncSender<Request>,
    document_sequence: Cell<u64>,
    pub events: Receiver<Result<WorkspaceEvent, String>>,
}

pub enum WorkspaceEvent {
    Loaded(Vec<PathBuf>),
    TrustCandidate { root: PathBuf, attach: bool },
    Attached(RepositoryStatus),
    Inspected(RepositoryStatus),
    ChangedFiles(PathBuf, Result<Arc<[ChangedFile]>, String>),
    FileTree(PathBuf, Result<Arc<FileTree>, String>),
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
    Discover {
        path: PathBuf,
        attach: bool,
    },
    Approve {
        root: PathBuf,
        attach: bool,
    },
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
                context.request_repaint_of(egui::ViewportId::ROOT);
                result.is_ok()
            };
            if let Err(message) = run(requests, &mut notify, data_directory) {
                notify(Err(message));
            }
        });
        Self {
            commands,
            document_sequence: Cell::new(0),
            events: updates,
        }
    }

    pub fn attach(&self, path: PathBuf) -> Result<(), String> {
        self.send(Request::Discover { path, attach: true })
    }

    pub fn request_trust(&self, path: PathBuf) -> Result<(), String> {
        self.send(Request::Discover {
            path,
            attach: false,
        })
    }

    pub fn inspect(&self, path: PathBuf) -> Result<(), String> {
        self.send(Request::Inspect(path))
    }

    pub fn approve(&self, root: PathBuf, attach: bool) -> Result<(), String> {
        self.send(Request::Approve { root, attach })
    }

    pub fn review(&self, root: PathBuf) -> Result<(), String> {
        self.send(Request::Review(root))
    }

    pub fn browse(&self, root: PathBuf) -> Result<(), String> {
        self.send(Request::Browse(root))
    }

    pub fn review_base(&self, root: PathBuf, path: PathBuf) -> Result<u64, String> {
        let id = self.document_sequence.get() + 1;
        self.send(Request::ReviewBase(id, root, path))?;
        self.document_sequence.set(id);
        Ok(id)
    }

    pub fn compare_disk(&self, path: PathBuf) -> Result<u64, String> {
        let id = self.document_sequence.get() + 1;
        self.send(Request::CompareDisk(id, path))?;
        self.document_sequence.set(id);
        Ok(id)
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
    let mut trusted = HashSet::new();
    for request in requests {
        let result = (|| match request {
            Request::SetJiraLink(target) => {
                let result = store
                    .set_jira_link(id, target.as_ref())
                    .map(|()| target)
                    .map_err(|error| error.to_string());
                Ok(WorkspaceEvent::JiraLink(result))
            }
            Request::LoadVerificationAttention => Ok(verification_attention(&store, id)),
            Request::Discover { path, attach } => {
                let root = if attach {
                    discover_repository(&path)?
                } else {
                    path.canonicalize().map_err(|error| error.to_string())?
                };
                Ok(WorkspaceEvent::TrustCandidate { root, attach })
            }
            Request::Approve { root, attach } => {
                if root.canonicalize().map_err(|error| error.to_string())? != root {
                    return Err(
                        "The repository path changed. Confirm its current location.".to_owned()
                    );
                }
                let status = git::inspect_exact(&root).map_err(|error| error.to_string())?;
                if attach {
                    store
                        .attach_repository(id, &status.root)
                        .map_err(|error| error.to_string())?;
                }
                trusted.insert(root);
                Ok(if attach {
                    WorkspaceEvent::Attached(status)
                } else {
                    WorkspaceEvent::Inspected(status)
                })
            }
            Request::Inspect(path) => trusted_root(&trusted, &path)
                .and_then(git::inspect_exact)
                .map(WorkspaceEvent::Inspected)
                .map_err(|error| error.to_string()),
            Request::Review(root) => {
                let result = trusted_root(&trusted, &root)
                    .and_then(git::changed_files)
                    .map(Arc::from)
                    .map_err(|error| error.to_string());
                Ok(WorkspaceEvent::ChangedFiles(root, result))
            }
            Request::Browse(root) => {
                let result = trusted_root(&trusted, &root)
                    .and_then(git::repository_files)
                    .map_err(|error| error.to_string())
                    .and_then(FileTree::from_paths)
                    .map(Arc::new);
                Ok(WorkspaceEvent::FileTree(root, result))
            }
            Request::LoadDecisions => Ok(WorkspaceEvent::Decisions(
                store
                    .recent_decisions(id)
                    .map_err(|error| error.to_string()),
            )),
            Request::RecordDecision(source, text) => Ok(WorkspaceEvent::DecisionSaved(
                store
                    .record_decision(id, &source, &text)
                    .map_err(|error| error.to_string()),
            )),
            Request::ReviewBase(id, root, path) => {
                let result = trusted_root(&trusted, &root)
                    .and_then(|root| read_review_base(root, &path))
                    .map_err(|error| error.to_string());
                Ok(WorkspaceEvent::ReviewBase(id, result))
            }
            Request::CompareDisk(id, path) => {
                let result =
                    crate::document::compare_disk(&path).map_err(|error| error.to_string());
                Ok(WorkspaceEvent::DiskVersion(id, result))
            }
            Request::LoadVerification(project) => {
                let result = trusted_root(&trusted, &project)
                    .map_err(|error| error.to_string())
                    .and_then(|root| read_verification(&store, id, root));
                Ok(WorkspaceEvent::VerificationLoaded(project, result))
            }
            Request::RecordVerification {
                project,
                commit,
                summary,
                passed,
            } => {
                let result = (|| {
                    let status = trusted_root(&trusted, &project)
                        .and_then(git::inspect_exact)
                        .map_err(|error| error.to_string())?;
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
                Ok(WorkspaceEvent::VerificationRecorded(project, result))
            }
            Request::RecordAssistant(provider) => {
                store
                    .record_assistant_start(today(), provider)
                    .map_err(|error| error.to_string())?;
                store
                    .recent_assistant_starts(today())
                    .map(|counts| WorkspaceEvent::Activity(Box::new(counts)))
                    .map_err(|error| error.to_string())
            }
        })();
        if !notify(result) {
            break;
        }
    }
    Ok(())
}

pub(crate) fn discover_repository(path: &Path) -> Result<PathBuf, String> {
    let directory = path.canonicalize().map_err(|error| error.to_string())?;
    if !directory.is_dir() {
        return Err("Choose a directory in a Git repository.".to_owned());
    }
    directory
        .ancestors()
        .find(|path| {
            path.join(".git")
                .metadata()
                .is_ok_and(|metadata| metadata.is_file() || metadata.is_dir())
        })
        .map(Path::to_path_buf)
        .ok_or_else(|| "No Git working tree was found for this directory.".to_owned())
}

fn trusted_root<'a>(trusted: &'a HashSet<PathBuf>, root: &Path) -> std::io::Result<&'a Path> {
    trusted
        .get(&root.canonicalize()?)
        .map(PathBuf::as_path)
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "Trust this repository before inspecting it with Git.",
            )
        })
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
    let status = git::inspect_exact(root).map_err(|error| error.to_string())?;
    let latest = store
        .latest_verification(id, &status.root)
        .map_err(|error| error.to_string())?;
    Ok(VerificationSnapshot { status, latest })
}

fn read_review_base(root: &Path, path: &Path) -> std::io::Result<ReviewBase> {
    let revision = git::inspect_exact(root)?.head;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    fn receive(workspace: &Workspace) -> Result<WorkspaceEvent, String> {
        workspace
            .events
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
    }

    #[test]
    fn approval_applies_only_to_the_confirmed_repository_in_this_session() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("repo");
        let other = temporary.path().join("other");
        let data = temporary.path().join("data");
        for repository in [&root, &other] {
            assert!(Command::new("git")
                .args(["-c", "init.templateDir=", "init", "-q"])
                .arg(repository)
                .status()
                .unwrap()
                .success());
        }
        let nested = root.join("nested");
        std::fs::create_dir(&nested).unwrap();
        let root = root.canonicalize().unwrap();

        let workspace = Workspace::start(egui::Context::default(), Some(data.clone()));
        for _ in 0..4 {
            receive(&workspace).unwrap();
        }
        workspace.attach(nested).unwrap();
        assert!(
            matches!(receive(&workspace), Ok(WorkspaceEvent::TrustCandidate { root: path, attach: true }) if path == root)
        );
        workspace.inspect(root.clone()).unwrap();
        assert!(
            matches!(receive(&workspace), Err(message) if message.contains("Trust this repository"))
        );
        workspace.approve(root.clone(), true).unwrap();
        let Ok(WorkspaceEvent::Attached(status)) = receive(&workspace) else {
            panic!("The approved repository did not attach");
        };
        assert_eq!(status.root.canonicalize().unwrap(), root);
        workspace.review(other.clone()).unwrap();
        assert!(
            matches!(receive(&workspace), Ok(WorkspaceEvent::ChangedFiles(path, Err(message)))
            if path == other && message.contains("Trust this repository"))
        );
        workspace
            .record_decision(status.root.clone(), "Keep compatibility".to_owned())
            .unwrap();
        assert!(matches!(
            receive(&workspace),
            Ok(WorkspaceEvent::DecisionSaved(Ok(())))
        ));
        drop(workspace);

        let workspace = Workspace::start(egui::Context::default(), Some(data));
        assert!(
            matches!(receive(&workspace), Ok(WorkspaceEvent::Loaded(roots)) if roots == [status.root])
        );
        for _ in 0..3 {
            receive(&workspace).unwrap();
        }
        workspace.load_decisions().unwrap();
        assert!(
            matches!(receive(&workspace), Ok(WorkspaceEvent::Decisions(Ok(items)))
            if items.len() == 1 && items[0].text == "Keep compatibility")
        );
        workspace.inspect(root).unwrap();
        assert!(
            matches!(receive(&workspace), Err(message) if message.contains("Trust this repository"))
        );
    }
}
