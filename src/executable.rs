use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) fn resolve(program: &str, project: &Path) -> io::Result<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    find(program, project, &path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("Could not find {program} in an absolute PATH directory outside the project"),
        )
    })
}

fn find(program: &str, project: &Path, path: &OsStr) -> Option<PathBuf> {
    let project = project.canonicalize().ok()?;
    let file = if cfg!(windows) {
        format!("{program}.exe")
    } else {
        program.to_owned()
    };
    std::env::split_paths(path)
        .filter(|directory| directory.is_absolute())
        .filter_map(|directory| directory.join(&file).canonicalize().ok())
        .find(|candidate| !candidate.starts_with(&project) && is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_relative_paths_and_executables_from_the_project() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("project");
        let trusted = root.path().join("bin");
        std::fs::create_dir(&project).unwrap();
        std::fs::create_dir(&trusted).unwrap();
        let name = if cfg!(windows) { "codex.exe" } else { "codex" };
        for directory in [&project, &trusted] {
            let path = directory.join(name);
            std::fs::write(&path, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            }
        }

        let search = std::env::join_paths([Path::new("."), &project, &trusted]).unwrap();
        assert_eq!(
            find("codex", &project, &search),
            Some(trusted.join(name).canonicalize().unwrap())
        );
    }
}
