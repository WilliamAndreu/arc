//! Launch specifications for provider-owned CLI sessions.

use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assistant {
    Codex,
    ClaudeCode,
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
        if !project.is_absolute() || !project.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Choose an existing absolute project directory",
            ));
        }
        let mut command = Command::new(self.executable());
        command.current_dir(project);
        if let Some(model) = model {
            if !valid_model(model) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Invalid model identifier",
                ));
            }
            command.arg("--model").arg(OsStr::new(model));
        }
        Ok(command)
    }

    pub fn version_command(self) -> Command {
        let mut command = Command::new(self.executable());
        command.arg("--version");
        command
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
        let command = Assistant::Codex.launch(&directory, None).unwrap();
        assert_eq!(command.get_program(), "codex");
        assert_eq!(command.get_current_dir(), Some(directory.as_path()));
        assert_eq!(command.get_args().count(), 0);
    }

    #[test]
    fn passes_model_as_a_single_argument() {
        let directory = std::env::current_dir().unwrap();
        let command = Assistant::ClaudeCode
            .launch(&directory, Some("claude-sonnet-4-6"))
            .unwrap();
        assert_eq!(command.get_program(), "claude");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["--model", "claude-sonnet-4-6"]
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
