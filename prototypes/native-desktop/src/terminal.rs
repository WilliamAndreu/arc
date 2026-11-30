use eframe::egui;
use portable_pty::{native_pty_system, Child, CommandBuilder, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

const ROWS: u16 = 16;
const COLUMNS: u16 = 100;

pub struct Terminal {
    child: Option<Box<dyn Child + Send + Sync>>,
    input: mpsc::SyncSender<Vec<u8>>,
    screen: Arc<Mutex<vt100::Parser>>,
    _master: Box<dyn portable_pty::MasterPty + Send>,
}

impl Terminal {
    pub fn start(directory: &Path, context: egui::Context) -> Result<Self, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: ROWS,
                cols: COLUMNS,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())?;
        let mut command = CommandBuilder::new_default_prog();
        command.cwd(directory);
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

        let screen = Arc::new(Mutex::new(vt100::Parser::new(ROWS, COLUMNS, 0)));
        let (input, commands) = mpsc::sync_channel::<Vec<u8>>(8);
        let terminal = Self {
            child: Some(child),
            input,
            screen,
            _master: pair.master,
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
                    drop(parser);
                    context.request_repaint();
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(terminal)
    }

    pub fn send_line(&self, line: &str) -> Result<(), String> {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\r');
        self.input.try_send(bytes).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => "The terminal input queue is full.".to_owned(),
            mpsc::TrySendError::Disconnected(_) => {
                "The shell is no longer accepting input.".to_owned()
            }
        })
    }

    pub fn screen(&self) -> String {
        self.screen
            .lock()
            .map(|parser| parser.screen().contents())
            .unwrap_or_default()
    }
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
    fn shell_returns_command_output() {
        let directory = tempfile::tempdir().unwrap();
        let terminal = Terminal::start(directory.path(), egui::Context::default()).unwrap();
        terminal.send_line("echo ARC_PTY_READY").unwrap();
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
}
