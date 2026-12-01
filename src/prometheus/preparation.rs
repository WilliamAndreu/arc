use super::{validate_specification, PinnedRuntime, ProjectSnapshot, ValidatedSpecification};
use std::io;
use std::path::{Path, PathBuf};

/// Owns the inputs for a single execution. Dropping this value removes them.
#[derive(Debug)]
pub struct PreparedRun {
    runtime: PinnedRuntime,
    snapshot: ProjectSnapshot,
    specification_path: PathBuf,
    specification: ValidatedSpecification,
    #[cfg(target_os = "linux")]
    pub(super) source_project: PathBuf,
    #[cfg(target_os = "linux")]
    pub(super) source_engine: PathBuf,
}

impl PreparedRun {
    /// Stage an approved specification and commit together before starting a process.
    pub fn prepare(
        engine: &Path,
        project: &Path,
        approved_commit: &str,
        approved_spec_sha256: &str,
        source: &str,
    ) -> io::Result<Self> {
        let specification = validate_specification(engine, project, source)?;
        if specification.spec_sha256 != approved_spec_sha256 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The specification changed after validation. Validate it again before running.",
            ));
        }
        let runtime = PinnedRuntime::prepare(engine)?;
        let snapshot = ProjectSnapshot::prepare(project, approved_commit)?;
        let specification_path = runtime.path().join("approved-specification.json");
        std::fs::write(&specification_path, source)?;
        Ok(Self {
            runtime,
            snapshot,
            specification_path,
            specification,
            #[cfg(target_os = "linux")]
            source_project: project.canonicalize()?,
            #[cfg(target_os = "linux")]
            source_engine: engine.canonicalize()?,
        })
    }

    pub fn runtime_path(&self) -> &Path {
        self.runtime.path()
    }

    pub fn project(&self) -> &ProjectSnapshot {
        &self.snapshot
    }

    pub fn specification_path(&self) -> &Path {
        &self.specification_path
    }

    pub fn specification(&self) -> &ValidatedSpecification {
        &self.specification
    }
}
