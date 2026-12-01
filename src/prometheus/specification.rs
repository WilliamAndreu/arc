use crate::{executable, git};
use serde::Deserialize;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

pub const ENGINE_COMMIT: &str = "36912129d8147a5dac8782791df24bfef853c880";
const VALIDATOR_SHA256: &str = "e94231cb971c181cd096bf6a7a16bbfe3a4112d2251ece6f0187f8bec1c739f8";
const MAX_SPECIFICATION_BYTES: usize = 256 * 1024;

const VALIDATE: &str = r#"
import hashlib
import json
import sys

payload = json.load(sys.stdin)
source = payload["validator"].encode("utf-8")
if hashlib.sha256(source).hexdigest() != sys.argv[1]:
    sys.exit(3)

namespace = {}
exec(compile(source, "prometheus/specification.py", "exec"), namespace)
try:
    spec = payload["specification"]
    order = namespace["validate"](json.loads(spec))
except (ValueError, RecursionError):
    sys.exit(2)
print(json.dumps({
    "task_order": order,
    "spec_sha256": hashlib.sha256(spec.encode("utf-8")).hexdigest(),
}))
"#;

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct ValidatedSpecification {
    pub task_order: Vec<String>,
    pub spec_sha256: String,
}

/// Validate an explicit local specification with the pinned engine contract.
/// This only evaluates the validator module and does not launch a provider.
pub fn validate_specification(
    engine: &Path,
    project: &Path,
    specification: &str,
) -> io::Result<ValidatedSpecification> {
    if specification.len() > MAX_SPECIFICATION_BYTES {
        return Err(io::Error::other(
            "Prometheus specifications are limited to 256 KiB",
        ));
    }
    let engine = engine.canonicalize()?;
    let python = executable::resolve("python3", project)
        .or_else(|_| executable::resolve("python", project))?;
    if python.starts_with(&engine) {
        return Err(io::Error::other(
            "Choose a Python installation outside the engine checkout",
        ));
    }
    let source = git::git(
        &engine,
        &[
            "--no-replace-objects",
            "show",
            &format!("{ENGINE_COMMIT}:prometheus/specification.py"),
        ],
    )
    .map_err(|_| {
        io::Error::other("The pinned Prometheus validator was not found in the checkout")
    })?;
    let payload = serde_json::to_vec(&serde_json::json!({
        "validator": source,
        "specification": specification,
    }))?;
    let mut child = Command::new(python)
        .args(["-I", "-S", "-B", "-c", VALIDATE, VALIDATOR_SHA256])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = child
        .stdin
        .take()
        .expect("Python stdin was piped")
        .write_all(&payload);
    if result.is_err() {
        let _ = child.kill();
    }
    let output = child.wait_with_output()?;
    result?;
    match output.status.code() {
        Some(0) => serde_json::from_slice(&output.stdout)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Some(2) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The Prometheus specification is invalid",
        )),
        Some(3) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The pinned Prometheus validator did not match its SHA-256",
        )),
        _ => Err(io::Error::other(
            "Could not validate the Prometheus specification",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_large_specs_without_starting_external_tools() {
        let result = validate_specification(
            Path::new("missing"),
            Path::new("missing"),
            &" ".repeat(MAX_SPECIFICATION_BYTES + 1),
        );
        assert!(result.unwrap_err().to_string().contains("256 KiB"));
    }
}
