mod binary;
mod install;
mod profile;
mod prompt;
mod shell;
mod style;

use std::fs;
use std::io::{BufRead, ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Parser;

use crate::install::{FileState, ScriptInstall};
use crate::prompt::Prompt;
use crate::shell::Shell;
use crate::style::Style;

const DEFAULT_SCRIPT_DIR: &str = "/usr/local/bin";

#[derive(Parser)]
#[command(
    name = "awsume-rs-configure",
    version,
    about = "Interactively set up the shell integration of awsume-rs"
)]
struct ConfigureArgs {}

fn main() {
    ConfigureArgs::parse();
    let prompt = Prompt::new(std::io::stdin().lock(), std::io::stdout());
    if let Err(err) = run(prompt) {
        eprintln!("awsume-rs-configure: {err:#}");
        std::process::exit(1);
    }
}

fn run<R: BufRead, W: Write>(mut prompt: Prompt<R, W>) -> Result<()> {
    binary::ensure_in_path()?;
    let home = dirs::home_dir().context("cannot determine the home directory")?;

    let shell = prompt.ask("Shell", default_shell().name(), parse_shell)?;
    let dir = prompt.ask("Script directory", DEFAULT_SCRIPT_DIR, |answer| {
        parse_dir(answer, &home)
    })?;

    let script = ScriptInstall::plan(&dir, shell.script_name(), shell.script())?;
    let profile = ProfileUpdate::plan(shell, &home, &script.path)?;
    let profile_changed = profile.current.as_deref() != Some(profile.updated.as_str());

    let style = Style::for_stdout();
    print_script_changes(&script, style);
    profile.print_changes(&home, profile_changed, style)?;

    if script.state == FileState::UpToDate && !profile_changed {
        println!("\nAlready set up; nothing to change.");
        return Ok(());
    }
    if script.needs_sudo {
        println!("\n{}", style.header("Commands run with sudo:"));
        for args in script.sudo_commands(Path::new("TEMPORARY_FILE")) {
            println!("  sudo {}", shell_words::join(args));
        }
    }

    println!();
    if !prompt.confirm("Proceed?")? {
        println!("Cancelled; nothing was changed.");
        return Ok(());
    }

    script.run()?;
    if profile_changed {
        // Written in place to keep symlinks and permissions intact.
        fs::write(&profile.path, &profile.updated)
            .with_context(|| format!("cannot write {}", profile.path.display()))?;
    }

    println!("\nDone. Reload your profile:");
    println!("  source {}", display_path(&profile.path, &home));
    if let Some(note) = shell.completion_note() {
        println!("\n{note}");
    }
    Ok(())
}

fn default_shell() -> Shell {
    let current = shell::current_shell_name();
    if let Some(shell) = current.as_deref().and_then(Shell::from_name) {
        return shell;
    }
    if let Some(name) = current {
        println!("Your current shell ({name}) is not supported yet.");
    }
    Shell::Bash
}

fn parse_shell(answer: &str) -> Result<Shell> {
    Shell::from_name(answer).with_context(|| {
        let supported = Shell::ALL.map(Shell::name).join(", ");
        format!("'{answer}' is not supported (supported: {supported})")
    })
}

fn parse_dir(answer: &str, home: &Path) -> Result<PathBuf> {
    let path = if answer == "~" {
        home.to_path_buf()
    } else if let Some(rest) = answer.strip_prefix("~/") {
        home.join(rest)
    } else if answer.starts_with('~') {
        bail!("'{answer}' is not supported; enter the full path instead");
    } else {
        std::path::absolute(answer)?
    };
    if path.exists() && !path.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    Ok(path)
}

struct ProfileUpdate {
    path: PathBuf,
    /// `None` when the file does not exist yet.
    current: Option<String>,
    updated: String,
    prelude: String,
    block: String,
}

impl ProfileUpdate {
    fn plan(shell: Shell, home: &Path, script_path: &Path) -> Result<Self> {
        let path = shell.profile_path(home);
        let current = match fs::read_to_string(&path) {
            Ok(content) => Some(content),
            Err(err) if err.kind() == ErrorKind::NotFound => None,
            Err(err) => {
                return Err(err).with_context(|| format!("cannot read {}", path.display()));
            }
        };
        let prelude = match current {
            Some(_) => String::new(),
            None => shell.new_profile_prelude(home),
        };
        let block = shell.profile_block(script_path)?;
        let updated = profile::upsert_block(current.as_deref().unwrap_or(&prelude), &block)
            .with_context(|| format!("cannot update {}", path.display()))?;
        Ok(Self {
            path,
            current,
            updated,
            prelude,
            block,
        })
    }

    fn print_changes(&self, home: &Path, changed: bool, style: Style) -> Result<()> {
        let path = display_path(&self.path, home);
        let current = self.current.as_deref().unwrap_or_default();
        if changed {
            let action = match self.current {
                None => "new",
                Some(_) if profile::has_block(current)? => "replace the awsume-rs block",
                Some(_) => "append",
            };
            println!("\n{}", style.header(&format!("--- {path} ({action}) ---")));
            if !self.prelude.is_empty() {
                println!("{}", style.content(&self.prelude));
            }
            print!("{}", style.content(&self.block));
        } else {
            println!(
                "\n{}",
                style.header(&format!("--- {path} (up to date) ---"))
            );
        }

        let manual = profile::manual_settings(current)?;
        if !manual.is_empty() {
            let warning = format!("Warning: {path} has other awsume-rs settings.");
            println!("\n{}", style.warning(&warning));
            println!("They are left as is; please remove them yourself:");
            for (number, line) in manual {
                println!("  {number}: {line}");
            }
        }
        Ok(())
    }
}

fn print_script_changes(script: &ScriptInstall, style: Style) {
    let state = match script.state {
        FileState::New => "new",
        FileState::Outdated => "overwrite",
        FileState::UpToDate => "up to date",
    };
    let sudo = if script.needs_sudo {
        ", installed with sudo"
    } else {
        ""
    };
    let header = format!("--- {} ({state}{sudo}) ---", script.path.display());
    println!("\n{}", style.header(&header));
    if script.state != FileState::UpToDate {
        print!("{}", style.content(script.content));
    }
}

fn display_path(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}
