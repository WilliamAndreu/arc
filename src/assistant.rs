//! Launch specifications for provider-owned CLI sessions.

mod probe;

pub use probe::{CliStatus, SignInStatus};

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assistant {
    Codex,
    ClaudeCode,
}

#[derive(Clone, Copy)]
pub enum SessionMode<'a> {
    New,
    ResumePicker,
    Resume(&'a str),
}

impl Assistant {
    pub fn executable(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::ClaudeCode => "claude",
        }
    }

    /// Build an interactive launch using the provider's own local authentication and settings.
    pub fn launch(self, project: &Path, model: Option<&str>) -> io::Result<Command> {
        self.launch_session(project, model, SessionMode::New)
    }

    pub fn launch_session(
        self,
        project: &Path,
        model: Option<&str>,
        mode: SessionMode<'_>,
    ) -> io::Result<Command> {
        self.launch_with(project, model, mode, crate::executable::resolve)
    }

    fn launch_with(
        self,
        project: &Path,
        model: Option<&str>,
        mode: SessionMode<'_>,
        resolve: impl FnOnce(&str, &Path) -> io::Result<PathBuf>,
    ) -> io::Result<Command> {
        if !project.is_absolute() || !project.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose an existing absolute project directory",
            ));
        }
        if model.is_some_and(|model| !valid_model(model)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid model identifier",
            ));
        }
        let session = match mode {
            SessionMode::Resume(name) => {
                if name.is_empty()
                    || name.trim() != name
                    || name.starts_with('-')
                    || name.len() > 256
                    || name.chars().any(char::is_control)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Invalid session ID or name",
                    ));
                }
                Some(name)
            }
            SessionMode::New | SessionMode::ResumePicker => None,
        };
        let resume = !matches!(mode, SessionMode::New);
        let mut command = Command::new(resolve(self.executable(), project)?);
        command.current_dir(project);
        if resume && self == Self::Codex {
            command.arg("resume");
        }
        if let Some(model) = model {
            command.arg("--model").arg(OsStr::new(model));
        }
        if resume && self == Self::ClaudeCode {
            command.arg("--resume");
        }
        if let Some(session) = session {
            command.arg(session);
        }
        Ok(command)
    }

    pub fn codex_profile_login(project: &Path, profile: &Path) -> io::Result<Command> {
        let project = project.canonicalize()?;
        let profile = profile.canonicalize()?;
        if !profile.is_dir() || profile.starts_with(&project) {
            return Err(io::Error::other(
                "Choose a Codex profile outside the project",
            ));
        }
        let mut command = Command::new(crate::executable::resolve("codex", &project)?);
        command
            .arg("login")
            .current_dir(std::env::temp_dir())
            .env("CODEX_HOME", profile);
        for name in ["OPENAI_API_KEY", "CODEX_API_KEY", "CODEX_ACCESS_TOKEN"] {
            command.env_remove(name);
        }
        Ok(command)
    }

    pub fn version_command(self, project: &Path) -> io::Result<Command> {
        let mut command = Command::new(crate::executable::resolve(self.executable(), project)?);
        command.arg("--version");
        Ok(command)
    }
}

fn valid_model(model: &str) -> bool {
    let mut bytes = model.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && model.len() <= 128
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"-_.:/@".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_official_program_and_project_directory() {
        let directory = std::env::current_dir().unwrap();
        let program = directory.join("codex");
        let command = Assistant::Codex
            .launch_with(&directory, None, SessionMode::New, |name, _| {
                assert_eq!(name, "codex");
                Ok(program.clone())
            })
            .unwrap();
        assert_eq!(command.get_program(), program.as_os_str());
        assert_eq!(command.get_current_dir(), Some(directory.as_path()));
        assert_eq!(command.get_args().count(), 0);
    }

    #[test]
    fn passes_model_as_a_single_argument() {
        let directory = std::env::current_dir().unwrap();
        let command = Assistant::ClaudeCode
            .launch_with(
                &directory,
                Some("claude-sonnet-4-6"),
                SessionMode::New,
                |name, _| {
                    assert_eq!(name, "claude");
                    Ok(directory.join(name))
                },
            )
            .unwrap();
        assert_eq!(command.get_program(), directory.join("claude").as_os_str());
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["--model", "claude-sonnet-4-6"]
        );
    }

    #[test]
    fn uses_provider_resume_commands_and_keeps_names_as_one_argument() {
        let directory = std::env::current_dir().unwrap();
        for (assistant, mode, expected) in [
            (
                Assistant::Codex,
                SessionMode::Resume("API review"),
                vec!["resume", "--model", "model", "API review"],
            ),
            (
                Assistant::ClaudeCode,
                SessionMode::Resume("API review"),
                vec!["--model", "model", "--resume", "API review"],
            ),
            (
                Assistant::Codex,
                SessionMode::ResumePicker,
                vec!["resume", "--model", "model"],
            ),
            (
                Assistant::ClaudeCode,
                SessionMode::ResumePicker,
                vec!["--model", "model", "--resume"],
            ),
        ] {
            let command = assistant
                .launch_with(&directory, Some("model"), mode, |name, _| {
                    Ok(directory.join(name))
                })
                .unwrap();
            assert_eq!(command.get_args().collect::<Vec<_>>(), expected);
        }
        assert_eq!(
            Assistant::Codex
                .launch_session(&directory, None, SessionMode::Resume("--last"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn rejects_invalid_options_as_models() {
        let directory = std::env::current_dir().unwrap();
        for model in ["", "--help", "contains spaces", "model\nother"] {
            assert_eq!(
                Assistant::Codex
                    .launch(&directory, Some(model))
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidInput
            );
        }
    }
}
