use crate::project_rules::SessionRules;
use eframe::egui;
use portable_pty::{native_pty_system, Child, CommandBuilder, ExitStatus, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const ROWS: u16 = 16;
const COLUMNS: u16 = 100;

pub struct Terminal {
    child: Option<Box<dyn Child + Send + Sync>>,
    process_id: Option<u32>,
    exit_status: Option<ExitStatus>,
    next_status_check: Instant,
    input: mpsc::SyncSender<Vec<u8>>,
    screen: Arc<Mutex<vt100::Parser<CursorReports>>>,
    _master: Box<dyn portable_pty::MasterPty + Send>,
    pub label: String,
    pub rules: Option<SessionRules>,
}

impl Terminal {
    pub fn start(directory: &Path, context: egui::Context) -> Result<Self, String> {
        Self::spawn(
            directory,
            context,
            CommandBuilder::new_default_prog(),
            crate::terminal_provider_name(None),
        )
    }

    pub fn start_agent(
        assistant: arc_workspace::assistant::Assistant,
        directory: &Path,
        model: Option<&str>,
        mode: arc_workspace::assistant::SessionMode<'_>,
        context: egui::Context,
    ) -> Result<Self, String> {
        let launch = assistant
            .launch_session(directory, model, mode)
            .map_err(|error| error.to_string())?;
        let mut command = CommandBuilder::new(launch.get_program());
        command.args(launch.get_args());
        let mut terminal = Self::spawn(
            directory,
            context.clone(),
            command,
            crate::terminal_provider_name(Some(assistant)),
        )?;
        terminal.rules = Some(SessionRules::start(directory, &context));
        Ok(terminal)
    }

    fn spawn(
        directory: &Path,
        context: egui::Context,
        mut command: CommandBuilder,
        label: &str,
    ) -> Result<Self, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: ROWS,
                cols: COLUMNS,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())?;
        command.cwd(directory);
        command.env("TERM", "xterm-256color");
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| error.to_string())?;
        let mut writer = pair
            .master
            .take_writer()
            .map_err(|error| error.to_string())?;
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| error.to_string())?;
        drop(pair.slave);

        let screen = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            ROWS,
            COLUMNS,
            0,
            CursorReports::default(),
        )));
        let (input, commands) = mpsc::sync_channel::<Vec<u8>>(8);
        let process_id = child.process_id();
        let terminal = Self {
            child: Some(child),
            process_id,
            exit_status: None,
            next_status_check: Instant::now(),
            input,
            screen,
            _master: pair.master,
            label: label.to_owned(),
            rules: None,
        };
        thread::Builder::new()
            .name("terminal-writer".to_owned())
            .spawn(move || {
                for bytes in commands {
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        let output = Arc::clone(&terminal.screen);
        let replies = terminal.input.clone();
        let owner_viewport = context.viewport_id();
        thread::Builder::new()
            .name("terminal-reader".to_owned())
            .spawn(move || {
                let mut bytes = [0; 8192];
                while let Ok(count) = reader.read(&mut bytes) {
                    if count == 0 {
                        break;
                    }
                    let Ok(mut parser) = output.lock() else { break };
                    parser.process(&bytes[..count]);
                    let report = parser.callbacks_mut().pending.take();
                    drop(parser);
                    if let Some(report) = report {
                        let _ = replies.try_send(report);
                    }
                    context.request_repaint_of(owner_viewport);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(terminal)
    }

    pub fn send(&self, bytes: Vec<u8>) -> Result<(), String> {
        if bytes.len() > 16 * 1024 {
            return Err("Terminal input exceeds 16 KiB.".to_owned());
        }
        self.input.try_send(bytes).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => "The terminal input queue is full.".to_owned(),
            mpsc::TrySendError::Disconnected(_) => {
                "The shell is no longer accepting input.".to_owned()
            }
        })
    }

    pub fn update_process_status(&mut self, context: &egui::Context) -> std::io::Result<()> {
        let Some(child) = &mut self.child else {
            return Ok(());
        };
        let now = Instant::now();
        if now >= self.next_status_check {
            let interval = Duration::from_millis(500);
            self.next_status_check = now + interval;
            context.request_repaint_after(interval);
            if let Some(status) = child.try_wait()? {
                self.child = None;
                self.exit_status = Some(status);
            }
        } else {
            context.request_repaint_after(self.next_status_check - now);
        }
        Ok(())
    }

    pub fn process_id(&self) -> Option<u32> {
        self.process_id
    }

    pub fn exit_status(&self) -> Option<&ExitStatus> {
        self.exit_status.as_ref()
    }

    pub fn input(&self, events: &[egui::Event]) -> Result<(), String> {
        let (application_cursor, bracketed_paste) = self
            .screen
            .lock()
            .map(|parser| {
                (
                    parser.screen().application_cursor(),
                    parser.screen().bracketed_paste(),
                )
            })
            .unwrap_or_default();
        let mut bytes = Vec::new();
        for event in events {
            match event {
                egui::Event::Text(text) => bytes.extend_from_slice(text.as_bytes()),
                egui::Event::Paste(text) => {
                    if bracketed_paste {
                        bytes.extend_from_slice(b"\x1b[200~");
                    }
                    bytes.extend_from_slice(text.as_bytes());
                    if bracketed_paste {
                        bytes.extend_from_slice(b"\x1b[201~");
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    push_key(&mut bytes, *key, *modifiers, application_cursor);
                }
                _ => {}
            }
        }
        if bytes.is_empty() {
            Ok(())
        } else {
            self.send(bytes)
        }
    }

    pub fn screen(&self) -> String {
        self.screen
            .lock()
            .map(|parser| parser.screen().contents())
            .unwrap_or_default()
    }
}

#[derive(Default)]
struct CursorReports {
    pending: Option<Vec<u8>>,
}

impl vt100::Callbacks for CursorReports {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        prefix: Option<u8>,
        intermediate: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        // ConPTY inherits the terminal cursor and waits for this response at startup.
        if command == 'n'
            && intermediate.is_none()
            && matches!(prefix, None | Some(b'?'))
            && params == [&[6][..]]
        {
            let (row, column) = screen.cursor_position();
            let prefix = if prefix.is_some() { "?" } else { "" };
            self.pending = Some(format!("\x1b[{prefix}{};{}R", row + 1, column + 1).into_bytes());
        }
    }
}

fn push_key(
    bytes: &mut Vec<u8>,
    key: egui::Key,
    modifiers: egui::Modifiers,
    application_cursor: bool,
) {
    use egui::Key;
    if modifiers.ctrl && !modifiers.alt {
        let name = key.name().as_bytes();
        if let [letter @ b'A'..=b'Z'] = name {
            bytes.push(letter - b'A' + 1);
            return;
        }
    }
    let sequence: &[u8] = match key {
        Key::Enter => b"\r",
        Key::Tab if modifiers.shift => b"\x1b[Z",
        Key::Tab => b"\t",
        Key::Backspace => b"\x7f",
        Key::Escape => b"\x1b",
        Key::ArrowUp => {
            if application_cursor {
                b"\x1bOA"
            } else {
                b"\x1b[A"
            }
        }
        Key::ArrowDown => {
            if application_cursor {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            }
        }
        Key::ArrowRight => {
            if application_cursor {
                b"\x1bOC"
            } else {
                b"\x1b[C"
            }
        }
        Key::ArrowLeft => {
            if application_cursor {
                b"\x1bOD"
            } else {
                b"\x1b[D"
            }
        }
        Key::Home => b"\x1b[H",
        Key::End => b"\x1b[F",
        Key::Delete => b"\x1b[3~",
        Key::PageUp => b"\x1b[5~",
        Key::PageDown => b"\x1b[6~",
        _ => return,
    };
    bytes.extend_from_slice(sequence);
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn reaps_the_shell_and_retains_its_exit_status() {
        let directory = tempfile::tempdir().unwrap();
        let context = egui::Context::default();
        let mut terminal = Terminal::start(directory.path(), context.clone()).unwrap();
        #[cfg(not(windows))]
        assert!(terminal.process_id().is_some());
        terminal.send(b"exit 7\r".to_vec()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while terminal.exit_status().is_none() && Instant::now() < deadline {
            terminal.update_process_status(&context).unwrap();
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(terminal.exit_status().map(ExitStatus::exit_code), Some(7));
        assert!(terminal.child.is_none());
    }

    #[test]
    fn shell_returns_command_output() {
        let directory = tempfile::tempdir().unwrap();
        let terminal = Terminal::start(directory.path(), egui::Context::default()).unwrap();
        let command = if cfg!(windows) {
            "echo ARC_PTY_READY\r"
        } else {
            "printf '\\n%s\\n' ARC_PTY_READY\r"
        };
        terminal.send(command.as_bytes().to_vec()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if terminal
                .screen()
                .lines()
                .any(|line| line.trim() == "ARC_PTY_READY")
            {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("The shell did not return PTY output: {}", terminal.screen());
    }

    #[test]
    fn encodes_application_keys_and_control_input() {
        let mut bytes = Vec::new();
        push_key(&mut bytes, egui::Key::ArrowUp, egui::Modifiers::NONE, true);
        push_key(&mut bytes, egui::Key::C, egui::Modifiers::CTRL, false);
        push_key(&mut bytes, egui::Key::Enter, egui::Modifiers::NONE, false);
        assert_eq!(bytes, b"\x1bOA\x03\r");
    }

    #[test]
    fn answers_the_conpty_cursor_query() {
        let mut parser = vt100::Parser::new_with_callbacks(16, 100, 0, CursorReports::default());
        parser.process(b"abc\x1b[6");
        assert!(parser.callbacks().pending.is_none());
        parser.process(b"n");
        assert_eq!(
            parser.callbacks().pending.as_deref(),
            Some(&b"\x1b[1;4R"[..])
        );
    }
}
