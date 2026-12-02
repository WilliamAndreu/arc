use super::runtime::sha256;
use super::{read_summary, PreparedRun, RunProcess, RunStatus, RunSummary, MAX_REPORT_BYTES};
use crate::executable;
use std::io::{self, Read};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Stdio};

const RUN: &str = r#"
import resource, runpy, sys
runtime = sys.argv.pop(1)
limit = int(sys.argv.pop(1))
resource.setrlimit(resource.RLIMIT_FSIZE, (limit, limit))
sys.path.insert(0, runtime)
runpy.run_module("prometheus", run_name="__main__")
"#;

/// Owns the supervised child and its approved inputs until the run is collected.
#[derive(Debug)]
pub struct RunExecution {
    process: RunProcess,
    prepared: PreparedRun,
    acceptance_digest: Option<String>,
}

impl RunExecution {
    /// Start a candidate run with an explicitly configured provider profile.
    pub fn start(prepared: PreparedRun, codex_profile: &Path) -> io::Result<Self> {
        Self::start_with_acceptance(prepared, codex_profile, None)
    }

    pub fn start_with_acceptance(
        prepared: PreparedRun,
        codex_profile: &Path,
        acceptance: Option<&str>,
    ) -> io::Result<Self> {
        if !codex_profile.is_absolute() {
            return Err(io::Error::other(
                "Choose an absolute path to the dedicated Codex profile",
            ));
        }
        let profile = codex_profile.canonicalize()?;
        if !profile.is_dir()
            || profile.starts_with(&prepared.source_project)
            || profile.starts_with(&prepared.source_engine)
        {
            return Err(io::Error::other(
                "Choose a Codex profile outside the project and engine",
            ));
        }

        let runtime = prepared.runtime_path();
        let tools = runtime.join("bin");
        std::fs::create_dir(&tools)?;
        let resolve = |name| {
            let path = executable::resolve(name, &prepared.source_project)?;
            if path.starts_with(&prepared.source_engine) {
                return Err(io::Error::other(
                    "Run executables must be outside the engine checkout",
                ));
            }
            Ok(path)
        };
        let python = resolve("python3")?;
        for name in ["git", "codex"] {
            symlink(resolve(name)?, tools.join(name))?;
        }
        let path =
            std::env::join_paths([tools.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                .map_err(io::Error::other)?;
        let acceptance_path = if let Some(source) = acceptance {
            validate_manifest(source)?;
            symlink(resolve("bwrap")?, tools.join("bwrap"))?;
            let path = runtime.join("acceptance.json");
            std::fs::write(&path, source)?;
            Some(path)
        } else {
            None
        };
        let output = std::fs::File::create(runtime.join("report.json"))?;
        let mut command = Command::new(python);
        command
            .args(["-I", "-S", "-B", "-c", RUN])
            .arg(runtime)
            .arg((MAX_REPORT_BYTES + 1).to_string())
            .arg("run")
            .arg(prepared.specification_path())
            .arg("--repo")
            .arg(prepared.project().path())
            .current_dir(runtime)
            .env_clear()
            .env("PATH", path)
            .env("CODEX_HOME", profile)
            .env("LANG", "C.UTF-8")
            .stdin(Stdio::null())
            .stdout(Stdio::from(output))
            .stderr(Stdio::null());
        if let Some(path) = acceptance_path {
            command.arg("--acceptance").arg(path);
        }
        let process = RunProcess::spawn(&mut command)?;
        Ok(Self {
            process,
            prepared,
            acceptance_digest: acceptance.map(|source| sha256(source.as_bytes())),
        })
    }

    /// Return the completed report once the engine exits.
    pub fn poll(&mut self) -> io::Result<Option<RunSummary>> {
        let Some(status) = self.process.try_finish()? else {
            return Ok(None);
        };
        let code = status.code();
        if !matches!(code, Some(0 | 1)) {
            return Err(io::Error::other(format!(
                "Prometheus stopped without a report ({status})"
            )));
        }
        let file = std::fs::File::open(self.prepared.runtime_path().join("report.json"))?;
        let mut bytes = Vec::new();
        file.take(MAX_REPORT_BYTES + 1).read_to_end(&mut bytes)?;
        let report = read_summary(bytes.as_slice())?;
        let identity: ReportIdentity = serde_json::from_slice(&bytes)?;
        if report.base_commit != self.prepared.project().commit()
            || identity.spec_sha256 != self.prepared.specification().spec_sha256
            || !matches_acceptance(self.acceptance_digest.as_deref(), &identity, &report)
            || (code == Some(1)) != (report.status == RunStatus::Blocked)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The report does not match the approved run",
            ));
        }
        Ok(Some(report))
    }

    pub fn cancel(mut self) -> io::Result<()> {
        self.process.cancel()?;
        Ok(())
    }
}

#[derive(serde::Deserialize)]
struct ReportIdentity {
    spec_sha256: String,
    acceptance_sha256: Option<String>,
}

fn matches_acceptance(
    expected: Option<&str>,
    identity: &ReportIdentity,
    report: &RunSummary,
) -> bool {
    if report.verification.is_some() {
        expected.is_some() && identity.acceptance_sha256.as_deref() == expected
    } else {
        identity.acceptance_sha256.is_none()
            && (expected.is_none() || report.status == RunStatus::Blocked)
    }
}

fn validate_manifest(source: &str) -> io::Result<()> {
    use serde_json::Value;
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose a valid Prometheus acceptance manifest",
        )
    };
    if source.len() > 256 * 1024 {
        return Err(invalid());
    }
    let value: Value = serde_json::from_str(source).map_err(|_| invalid())?;
    let fields = value.as_object().ok_or_else(invalid)?;
    let path = fields.get("path").and_then(Value::as_str);
    let function = fields.get("function").and_then(Value::as_str);
    let cases = fields.get("cases").and_then(Value::as_array);
    if fields.len() != 3
        || !path.is_some_and(|path| path.ends_with(".py"))
        || !function.is_some_and(|function| !function.is_empty())
        || !cases.is_some_and(|cases| {
            (1..=20).contains(&cases.len())
                && cases.iter().all(|case| {
                    case.as_object().is_some_and(|fields| {
                        fields.len() == 2
                            && fields.contains_key("expected")
                            && fields.get("args").is_some_and(Value::is_array)
                    })
                })
        })
    {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_requires_at_least_one_case_with_arguments_and_expected_value() {
        let good = r#"{"path":"src/titles.py","function":"normalize_title","cases":[{"args":[" text "],"expected":"text"}]}"#;
        let empty = r#"{"path":"src/titles.py","function":"normalize_title","cases":[]}"#;
        let incomplete = r#"{"path":"src/titles.py","function":"normalize_title","cases":[{"args":[" text "]}]}"#;
        assert!(validate_manifest(good).is_ok());
        assert_eq!(
            validate_manifest(empty).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            validate_manifest(incomplete).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
