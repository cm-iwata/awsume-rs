use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use rustix::fs::Access;

const BINARY_NAME: &str = "awsume-rs";

/// Fails unless the shell scripts, which run `command awsume-rs`, can find the
/// binary in `PATH`.
pub fn ensure_in_path() -> Result<()> {
    if is_in_path(&env::var_os("PATH").unwrap_or_default()) {
        return Ok(());
    }
    // Both binaries are usually built or installed into the same directory.
    let sibling = env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(BINARY_NAME))
        .filter(|path| is_executable(path));
    bail!(not_found_message(sibling.as_deref()));
}

fn is_in_path(path_var: &OsStr) -> bool {
    env::split_paths(path_var).any(|dir| is_executable(&dir.join(BINARY_NAME)))
}

fn is_executable(path: &Path) -> bool {
    path.is_file() && rustix::fs::access(path, Access::EXEC_OK).is_ok()
}

fn not_found_message(binary: Option<&Path>) -> String {
    let found = binary
        .map(|path| format!("The binary is at {}\n", path.display()))
        .unwrap_or_default();
    let dir = binary
        .and_then(Path::parent)
        .map_or_else(|| PathBuf::from("/path/to/directory"), Path::to_path_buf);
    format!(
        "{BINARY_NAME} was not found in PATH.\n\
         {found}\
         Do one of the following, then run awsume-rs-configure again:\n  \
         - Put the {BINARY_NAME} binary in a directory that is in PATH (e.g. /usr/local/bin)\n  \
         - Add the directory that contains the {BINARY_NAME} binary to PATH:\n      \
         export PATH={}:\"$PATH\"",
        shell_words::quote(&dir.to_string_lossy())
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn finds_only_executable_files() {
        let root = tempfile::tempdir().unwrap();
        let path_var = env::join_paths([Path::new("/nonexistent"), root.path()]).unwrap();
        assert!(!is_in_path(&path_var));

        let binary = root.path().join(BINARY_NAME);
        fs::write(&binary, "").unwrap();
        fs::set_permissions(&binary, Permissions::from_mode(0o644)).unwrap();
        assert!(!is_in_path(&path_var));

        fs::set_permissions(&binary, Permissions::from_mode(0o755)).unwrap();
        assert!(is_in_path(&path_var));

        fs::remove_file(&binary).unwrap();
        fs::create_dir(&binary).unwrap();
        assert!(!is_in_path(&path_var));
    }

    #[test]
    fn message_shows_known_location() {
        let message = not_found_message(Some(Path::new("/opt/my tools/awsume-rs")));
        assert!(message.contains("The binary is at /opt/my tools/awsume-rs\n"));
        assert!(message.contains("export PATH='/opt/my tools':\"$PATH\""));
        assert!(!not_found_message(None).contains("The binary is at"));
    }
}
