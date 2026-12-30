use std::fs::{self, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use rustix::fs::Access;
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileState {
    New,
    Outdated,
    UpToDate,
}

/// Describes how the script will be installed. Creating it changes nothing.
pub struct ScriptInstall {
    pub path: PathBuf,
    pub state: FileState,
    pub needs_sudo: bool,
    dir: PathBuf,
    create_dir: bool,
    pub content: &'static str,
}

impl ScriptInstall {
    pub fn plan(dir: &Path, name: &str, content: &'static str) -> Result<Self> {
        let path = dir.join(name);
        let state = match fs::read(&path) {
            Ok(current) if current == content.as_bytes() => FileState::UpToDate,
            Ok(_) => FileState::Outdated,
            Err(err) if err.kind() == ErrorKind::NotFound => FileState::New,
            Err(err) => {
                return Err(err).with_context(|| format!("cannot read {}", path.display()));
            }
        };
        Ok(Self {
            path,
            state,
            needs_sudo: state != FileState::UpToDate && !is_writable(dir),
            dir: dir.to_path_buf(),
            create_dir: !dir.exists(),
            content,
        })
    }

    /// Arguments of each `sudo` call needed to install the file `source`.
    pub fn sudo_commands(&self, source: &Path) -> Vec<Vec<String>> {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut commands = Vec::new();
        if self.create_dir {
            commands.push(vec![
                "install".into(),
                "-d".into(),
                "-m".into(),
                "0755".into(),
                text(&self.dir),
            ]);
        }
        commands.push(vec![
            "install".into(),
            "-m".into(),
            "0644".into(),
            text(source),
            text(&self.path),
        ]);
        commands
    }

    pub fn run(&self) -> Result<()> {
        if self.state == FileState::UpToDate {
            return Ok(());
        }
        let result = if self.needs_sudo {
            self.install_with_sudo()
        } else {
            self.install_directly()
        };
        result.with_context(|| format!("cannot install {}", self.path.display()))
    }

    fn install_directly(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        // Same directory as the destination, so that the rename is atomic.
        let mut file = NamedTempFile::new_in(&self.dir)?;
        file.write_all(self.content.as_bytes())?;
        file.as_file()
            .set_permissions(Permissions::from_mode(0o644))?;
        file.persist(&self.path)?;
        Ok(())
    }

    fn install_with_sudo(&self) -> Result<()> {
        let mut file = NamedTempFile::new()?;
        file.write_all(self.content.as_bytes())?;
        for args in self.sudo_commands(file.path()) {
            let status = Command::new("sudo")
                .args(&args)
                .status()
                .context("cannot run sudo")?;
            if !status.success() {
                bail!("`sudo {}` failed ({status})", shell_words::join(&args));
            }
        }
        Ok(())
    }
}

/// Whether files can be created in `dir`, or in its nearest existing ancestor
/// when `dir` itself has yet to be created.
fn is_writable(dir: &Path) -> bool {
    dir.ancestors()
        .find(|path| path.exists())
        .is_some_and(|path| rustix::fs::access(path, Access::WRITE_OK | Access::EXEC_OK).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_reports_state_of_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let state = || ScriptInstall::plan(dir.path(), "s", "new").unwrap().state;
        assert_eq!(state(), FileState::New);
        fs::write(dir.path().join("s"), "old").unwrap();
        assert_eq!(state(), FileState::Outdated);
        fs::write(dir.path().join("s"), "new").unwrap();
        assert_eq!(state(), FileState::UpToDate);
    }

    #[test]
    fn missing_directory_is_created_on_run_only() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("a/b");
        let install = ScriptInstall::plan(&dir, "s", "new").unwrap();
        assert!(!install.needs_sudo);
        assert!(!dir.exists());
        assert_eq!(install.sudo_commands(Path::new("t")).len(), 2);

        install.run().unwrap();
        assert_eq!(fs::read_to_string(&install.path).unwrap(), "new");
        let mode = fs::metadata(&install.path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);
    }
}
