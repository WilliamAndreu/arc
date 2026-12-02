use super::Assistant;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PROBE_OUTPUT: u64 = 8 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum CliStatus {
    NotInstalled,
    Unavailable,
    Detected {
        version: Option<String>,
        sign_in: SignInStatus,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum SignInStatus {
    SignedIn,
    SignedOut,
    Unknown,
}

impl Assistant {
    /// Ask the installed CLI for its version and existing sign-in state.
    pub fn probe(self, project: &Path) -> CliStatus {
        let version = match self.version_command(project) {
            Ok(command) => command,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return CliStatus::NotInstalled
            }
            Err(_) => return CliStatus::Unavailable,
        };
        let mut sign_in = Command::new(version.get_program());
        sign_in.args(match self {
            Self::Codex => ["login", "status"],
            Self::ClaudeCode => ["auth", "status"],
        });
        let version = run(version)
            .ok()
            .filter(|(exit, _)| exit.success())
            .and_then(|(_, output)| parse_version(&output));
        let sign_in = run(sign_in)
            .ok()
            .map(|(exit, output)| read_sign_in(self, exit.code(), &output))
            .unwrap_or(SignInStatus::Unknown);
        CliStatus::Detected { version, sign_in }
    }

    pub fn codex_profile_status(project: &Path, profile: &Path) -> io::Result<SignInStatus> {
        let mut command = Self::codex_profile_login(project, profile)?;
        command.arg("status");
        let (exit, output) = run(command)?;
        Ok(read_sign_in(Self::Codex, exit.code(), &output))
    }
}

fn run(mut command: Command) -> io::Result<(ExitStatus, Vec<u8>)> {
    let (reader, writer) = io::pipe()?;
    command
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    drop(command);
    let (send, receive) = mpsc::sync_channel(1);
    if let Err(error) = thread::Builder::new()
        .name("assistant-output".to_owned())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = reader
                .take(MAX_PROBE_OUTPUT + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes);
            let _ = send.send(result);
        })
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let deadline = Instant::now() + PROBE_TIMEOUT;
    let exit = loop {
        match child.try_wait() {
            Ok(Some(exit)) => break exit,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result.err().unwrap_or_else(probe_timeout));
            }
        }
    };
    let output = receive
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| probe_timeout())??;
    if output.len() as u64 > MAX_PROBE_OUTPUT {
        return Err(io::Error::other(
            "Assistant status output exceeded its limit",
        ));
    }
    Ok((exit, output))
}

fn probe_timeout() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "Assistant status check timed out")
}

fn parse_version(output: &[u8]) -> Option<String> {
    std::str::from_utf8(output)
        .ok()?
        .split_ascii_whitespace()
        .find_map(|token| {
            let token = token.strip_prefix('v').unwrap_or(token);
            let (version, suffix) = token.split_once('-').unwrap_or((token, ""));
            let parts = version.split('.').collect::<Vec<_>>();
            let is_numeric = parts.len() == 3
                && parts.iter().all(|part| {
                    !part.is_empty()
                        && part.len() <= 5
                        && part.bytes().all(|byte| byte.is_ascii_digit())
                });
            let valid_suffix = suffix.is_empty()
                || ["alpha", "beta", "rc"].iter().any(|prefix| {
                    suffix.strip_prefix(prefix).is_some_and(|tail| {
                        tail.len() <= 6
                            && tail
                                .bytes()
                                .all(|byte| byte.is_ascii_digit() || byte == b'.')
                    })
                });
            (is_numeric && valid_suffix).then(|| token.to_owned())
        })
}

fn read_sign_in(assistant: Assistant, exit: Option<i32>, output: &[u8]) -> SignInStatus {
    match (assistant, exit) {
        (_, Some(0)) => SignInStatus::SignedIn,
        (Assistant::Codex, Some(1)) => {
            if String::from_utf8_lossy(output)
                .lines()
                .any(|line| line.trim() == "Not logged in")
            {
                SignInStatus::SignedOut
            } else {
                SignInStatus::Unknown
            }
        }
        (Assistant::ClaudeCode, Some(1)) => {
            let status = serde_json::from_slice::<serde_json::Value>(output).ok();
            if status.as_ref().is_some_and(|status| {
                status["loggedIn"].as_bool() == Some(false)
                    || status["authMethod"].as_str() == Some("none")
            }) {
                SignInStatus::SignedOut
            } else {
                SignInStatus::Unknown
            }
        }
        _ => SignInStatus::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_version_tokens() {
        assert_eq!(
            parse_version(b"codex-cli 0.172.0\n").as_deref(),
            Some("0.172.0")
        );
        assert_eq!(
            parse_version(b"2.1.331 (Claude Code)").as_deref(),
            Some("2.1.331")
        );
        assert_eq!(
            parse_version(b"codex-cli v0.172.0-alpha.2").as_deref(),
            Some("0.172.0-alpha.2")
        );
        assert_eq!(parse_version(b"1.2.3-secret-value"), None);
    }

    #[test]
    fn distinguishes_signed_out_from_an_unsupported_command() {
        assert_eq!(
            read_sign_in(Assistant::Codex, Some(1), b"Not logged in\n"),
            SignInStatus::SignedOut
        );
        assert_eq!(
            read_sign_in(Assistant::ClaudeCode, Some(1), br#"{"authMethod":"none"}"#),
            SignInStatus::SignedOut
        );
        assert_eq!(
            read_sign_in(Assistant::ClaudeCode, Some(1), b"unknown command"),
            SignInStatus::Unknown
        );
        assert_eq!(
            read_sign_in(Assistant::Codex, Some(0), b"redacted diagnostic"),
            SignInStatus::SignedIn
        );
    }
}
