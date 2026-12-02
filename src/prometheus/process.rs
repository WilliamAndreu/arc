use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus};

/// An isolated Linux process group for a local Prometheus run.
#[derive(Debug)]
pub struct RunProcess {
    child: Child,
    group: libc::pid_t,
    status: Option<ExitStatus>,
}

impl RunProcess {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let child = command.process_group(0).spawn()?;
        Ok(Self {
            group: child.id() as libc::pid_t,
            child,
            status: None,
        })
    }

    pub fn try_finish(&mut self) -> io::Result<Option<ExitStatus>> {
        if let Some(status) = self.status {
            return Ok(Some(status));
        }
        let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
        // Keep the leader unreaped until its group has been signalled, so its
        // PID cannot be reused as the process group ID in the meantime.
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                self.group as libc::id_t,
                info.as_mut_ptr(),
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if result == -1 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::Interrupted {
                Ok(None)
            } else {
                Err(error)
            };
        }
        if unsafe { info.assume_init().si_pid() } == 0 {
            return Ok(None);
        }
        self.stop_group().map(Some)
    }

    pub fn cancel(&mut self) -> io::Result<ExitStatus> {
        self.stop_group()
    }

    fn stop_group(&mut self) -> io::Result<ExitStatus> {
        if let Some(status) = self.status {
            return Ok(status);
        }
        // The negative PID addresses only the group created by spawn().
        if unsafe { libc::kill(-self.group, libc::SIGKILL) } == -1 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(error);
            }
        }
        let status = self.child.wait()?;
        self.status = Some(status);
        Ok(status)
    }
}

impl Drop for RunProcess {
    fn drop(&mut self) {
        let _ = self.stop_group();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    #[test]
    fn cancellation_stops_the_process_and_its_group() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "/bin/sleep 15 & printf '%s\\n' \"$!\"; wait"]);
        command.stdout(Stdio::piped());
        let mut process = RunProcess::spawn(&mut command).unwrap();
        let mut line = String::new();
        BufReader::new(process.child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let pid: u32 = line.trim().parse().unwrap();
        assert_eq!(process.cancel().unwrap().signal(), Some(libc::SIGKILL));
        let deadline = Instant::now() + Duration::from_secs(2);
        while let Ok(status) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            if status
                .rsplit_once(") ")
                .is_some_and(|(_, fields)| fields.starts_with("Z "))
            {
                break;
            }
            assert!(Instant::now() < deadline, "a group member is still running");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn preserves_normal_exit_status() {
        let mut process =
            RunProcess::spawn(Command::new("/bin/sh").args(["-c", "exit 7"])).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = process.try_finish().unwrap() {
                assert_eq!(status.code(), Some(7));
                assert_eq!(process.cancel().unwrap(), status);
                break;
            }
            assert!(Instant::now() < deadline, "process did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
