use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

const MAX_RULE_BYTES: u64 = 64 * 1024;
const RULE_PATHS: &[&str] = &[
    "AGENTS.md",
    "AGENTS.override.md",
    "CLAUDE.md",
    ".claude/CLAUDE.md",
];

#[derive(PartialEq, Eq)]
pub struct RulesSnapshot(Vec<(&'static str, Vec<u8>)>);

impl RulesSnapshot {
    pub fn read(repository: &Path) -> io::Result<Self> {
        let root = repository.canonicalize()?;
        let mut files = Vec::new();
        for &name in RULE_PATHS {
            let path = match root.join(name).canonicalize() {
                Ok(path) => path,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if !path.starts_with(&root) || !fs::metadata(&path)?.is_file() {
                return Err(io::Error::other(format!(
                    "{name} must point to a regular repository file"
                )));
            }
            let mut bytes = Vec::new();
            File::open(path)?
                .take(MAX_RULE_BYTES + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_RULE_BYTES {
                return Err(io::Error::other(format!("{name} exceeds 64 KiB")));
            }
            files.push((name, bytes));
        }
        Ok(Self(files))
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.0.iter().map(|(name, _)| *name)
    }
}

pub struct SessionRules {
    repository: PathBuf,
    pending: Option<Receiver<Result<RulesSnapshot, String>>>,
    initial: Option<RulesSnapshot>,
    status: String,
}

impl SessionRules {
    pub fn start(repository: &Path, context: &eframe::egui::Context) -> Self {
        let mut rules = Self {
            repository: repository.to_path_buf(),
            pending: None,
            initial: None,
            status: String::new(),
        };
        rules.check(context);
        rules
    }

    fn check(&mut self, context: &eframe::egui::Context) {
        let path = self.repository.clone();
        let context = context.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("project-rules".to_owned())
            .spawn(move || {
                let result = RulesSnapshot::read(&path).map_err(|error| error.to_string());
                let _ = sender.send(result);
                context.request_repaint();
            }) {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => self.status = format!("Could not check rules. {error}"),
        }
    }

    pub fn show(&mut self, ui: &mut eframe::egui::Ui) {
        if let Some(response) = self.pending.as_ref().map(Receiver::try_recv) {
            match response {
                Ok(Ok(snapshot)) => {
                    if let Some(initial) = &self.initial {
                        self.status = if *initial == snapshot {
                            "Rules unchanged".to_owned()
                        } else {
                            "Rules changed during session".to_owned()
                        };
                    } else {
                        self.status = if snapshot.names().next().is_none() {
                            "No local rule files".to_owned()
                        } else {
                            "Local rule files detected".to_owned()
                        };
                        self.initial = Some(snapshot);
                    }
                    self.pending = None;
                }
                Ok(Err(error)) => {
                    self.status = format!("Could not check rules. {error}");
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = "Rule check interrupted".to_owned();
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if ui
            .add_enabled(
                self.pending.is_none(),
                eframe::egui::Button::new(if self.pending.is_some() {
                    "Checking rules…"
                } else {
                    "Check rules"
                }),
            )
            .clicked()
        {
            self.check(ui.ctx());
        }
        if let Some(initial) = &self.initial {
            let names = initial.names().collect::<Vec<_>>().join(", ");
            ui.label(&self.status).on_hover_text(names);
        } else {
            ui.label(&self.status);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_rule_edits_even_when_size_is_unchanged() {
        let repository = tempfile::tempdir().unwrap();
        let root = repository.path();
        assert_eq!(RulesSnapshot::read(root).unwrap().names().count(), 0);
        fs::write(root.join("AGENTS.md"), "Use A").unwrap();
        let first = RulesSnapshot::read(root).unwrap();
        assert_eq!(first.names().collect::<Vec<_>>(), ["AGENTS.md"]);
        fs::write(root.join("AGENTS.md"), "Use B").unwrap();
        assert!(first != RulesSnapshot::read(root).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_rule_targets_outside_the_repository() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("repo");
        fs::create_dir(&root).unwrap();
        let outside = directory.path().join("outside");
        fs::write(&outside, "outside").unwrap();
        std::os::unix::fs::symlink(outside, root.join("AGENTS.md")).unwrap();
        assert!(RulesSnapshot::read(&root).is_err());
    }
}
