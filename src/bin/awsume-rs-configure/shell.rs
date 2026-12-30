use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::profile::{BLOCK_BEGIN, BLOCK_END};

/// Shells that can be set up. To support another one, add a variant and let
/// the compiler point at the places that need its settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Bash,
    Zsh,
}

impl Shell {
    pub const ALL: [Shell; 2] = [Shell::Bash, Shell::Zsh];

    pub fn name(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shell| shell.name() == name)
    }

    pub fn script_name(self) -> &'static str {
        match self {
            Shell::Bash => "awsume.bash",
            Shell::Zsh => "awsume.zsh",
        }
    }

    pub fn script(self) -> &'static str {
        match self {
            Shell::Bash => include_str!("../../../shell_scripts/awsume.bash"),
            Shell::Zsh => include_str!("../../../shell_scripts/awsume.zsh"),
        }
    }

    pub fn profile_path(self, home: &Path) -> PathBuf {
        match self {
            Shell::Bash => home.join(".bash_profile"),
            // Not ~/.zshenv: it is read before `compinit` can run, and by
            // non-interactive shells too.
            Shell::Zsh => std::env::var_os("ZDOTDIR")
                .filter(|dir| !dir.is_empty())
                .map_or_else(|| home.to_path_buf(), PathBuf::from)
                .join(".zshrc"),
        }
    }

    /// Initial content for a profile that does not exist yet.
    pub fn new_profile_prelude(self, home: &Path) -> String {
        match self {
            // Bash reads only the first of these files, so creating
            // ~/.bash_profile would silently disable the others.
            Shell::Bash => [".bash_login", ".profile"]
                .into_iter()
                .find(|name| home.join(name).is_file())
                .map(|name| format!("source ~/{name}\n"))
                .unwrap_or_default(),
            Shell::Zsh => String::new(),
        }
    }

    /// What the user may have to do themselves for tab-completion to work.
    pub fn completion_note(self) -> Option<&'static str> {
        match self {
            Shell::Bash => None,
            // Not run by the script: a second `compinit` slows down startup.
            Shell::Zsh => Some(
                "Tab-completion needs zsh's completion system. If it does not work, add this\n\
                 to your .zshrc:\n  \
                 autoload -Uz compinit\n  \
                 compinit",
            ),
        }
    }

    /// The marked block that loads the script installed at `script_path`.
    pub fn profile_block(self, script_path: &Path) -> Result<String> {
        let path = script_path
            .to_str()
            .with_context(|| format!("{} is not valid UTF-8", script_path.display()))?;
        match self {
            Shell::Bash | Shell::Zsh => {
                let source = format!("source {}", shell_words::quote(path));
                let alias = shell_words::quote(&source);
                Ok(format!(
                    "{BLOCK_BEGIN}\n{source}\nalias awsume-rs={alias}\n{BLOCK_END}\n"
                ))
            }
        }
    }
}

/// Name of the shell this command was started from, falling back to the login
/// shell when the parent process is something else (e.g. `cargo run`).
pub fn current_shell_name() -> Option<String> {
    parent_process_name()
        .as_deref()
        .and_then(shell_name)
        .or_else(|| std::env::var("SHELL").ok().as_deref().and_then(shell_name))
}

fn parent_process_name() -> Option<String> {
    let ppid = std::os::unix::process::parent_id().to_string();
    let output = Command::new("ps")
        .args(["-p", &ppid, "-o", "comm="])
        .output()
        .ok()?;
    String::from_utf8(output.stdout).ok()
}

/// Extracts the shell name from a command such as `/bin/bash` or `-bash`
/// (login shell). Returns `None` for anything that is not a known shell.
fn shell_name(command: &str) -> Option<String> {
    let name = command.trim().rsplit('/').next()?.trim_start_matches('-');
    [
        "bash", "zsh", "fish", "sh", "dash", "ksh", "tcsh", "csh", "pwsh", "nu",
    ]
    .contains(&name)
    .then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_shell_name() {
        assert_eq!(shell_name("-bash\n").as_deref(), Some("bash"));
        assert_eq!(shell_name("/bin/zsh").as_deref(), Some("zsh"));
        assert_eq!(shell_name("/usr/bin/cargo"), None);
        assert_eq!(shell_name(""), None);
    }

    #[test]
    fn block_for_plain_path() {
        assert_eq!(
            Shell::Bash
                .profile_block(Path::new("/usr/local/bin/awsume.bash"))
                .unwrap(),
            "# >>> awsume-rs >>>\n\
             source /usr/local/bin/awsume.bash\n\
             alias awsume-rs='source /usr/local/bin/awsume.bash'\n\
             # <<< awsume-rs <<<\n"
        );
    }

    #[test]
    fn block_quotes_special_characters() {
        let path = "/tmp/it's $HOME/awsume.bash";
        let block = Shell::Bash.profile_block(Path::new(path)).unwrap();
        let lines: Vec<&str> = block.lines().collect();
        assert_eq!(shell_words::split(lines[1]).unwrap(), ["source", path]);

        let alias = &shell_words::split(lines[2]).unwrap()[1];
        let command = alias.strip_prefix("awsume-rs=").unwrap();
        assert_eq!(shell_words::split(command).unwrap(), ["source", path]);
    }
}
