use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use assert_cmd::assert::Assert;
use predicates::prelude::*;
use tempfile::TempDir;

const SCRIPT: &str = include_str!("../shell_scripts/awsume.bash");
const ZSH_SCRIPT: &str = include_str!("../shell_scripts/awsume.zsh");

struct Env {
    root: TempDir,
}

impl Env {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("tempdir");
        for dir in ["home", "bin", "fake"] {
            fs::create_dir(root.path().join(dir)).expect("create dir");
        }
        let env = Self { root };
        let binary = env.path("fake/awsume-rs");
        fs::write(&binary, "#!/bin/sh\n").expect("write awsume-rs");
        set_mode(&binary, 0o755);
        env
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    fn profile(&self) -> PathBuf {
        self.path("home/.bash_profile")
    }

    fn script(&self) -> PathBuf {
        self.path("bin/awsume.bash")
    }

    /// Answers the shell question with its default, then the directory.
    fn configure(&self, answer: &str) -> Assert {
        self.configure_with(&format!("bash\n{}\n{answer}", self.path("bin").display()))
    }

    fn configure_with(&self, stdin: &str) -> Assert {
        self.command().write_stdin(stdin).assert()
    }

    fn command(&self) -> Command {
        let path = format!(
            "{}:{}",
            self.path("fake").display(),
            std::env::var("PATH").expect("PATH")
        );
        let mut command = Command::cargo_bin("awsume-rs-configure").expect("binary built");
        command
            .env("HOME", self.path("home"))
            .env("PATH", path)
            .env_remove("ZDOTDIR");
        command
    }

    /// Makes the script directory read-only and puts a fake `sudo` in PATH
    /// that logs its arguments and exits with `status`.
    fn require_sudo(&self, status: i32) {
        let sudo = self.path("fake/sudo");
        let log = self.path("sudo.log");
        fs::write(
            &sudo,
            format!(
                "#!/bin/sh\necho \"$@\" >> '{}'\nexit {status}\n",
                log.display()
            ),
        )
        .expect("write sudo");
        set_mode(&sudo, 0o755);
        set_mode(&self.path("bin"), 0o555);
    }
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("read file")
}

#[test]
fn installs_script_and_updates_profile() {
    let env = Env::new();
    fs::write(env.profile(), "export A=1\n").unwrap();

    env.configure("y\n")
        .success()
        .stdout(predicate::str::contains(SCRIPT))
        .stdout(predicate::str::contains("source ~/.bash_profile"));

    assert_eq!(read(&env.script()), SCRIPT);
    let script = env.script();
    let script = script.display();
    assert_eq!(
        read(&env.profile()),
        format!(
            "export A=1\n\n# >>> awsume-rs >>>\nsource {script}\n\
             alias awsume-rs='source {script}'\n# <<< awsume-rs <<<\n"
        )
    );
}

#[test]
fn fails_when_awsume_rs_is_not_in_path() {
    let env = Env::new();
    fs::remove_file(env.path("fake/awsume-rs")).unwrap();
    env.command()
        .env("PATH", env.path("fake"))
        .write_stdin(format!("bash\n{}\ny\n", env.path("bin").display()))
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains("awsume-rs was not found in PATH"))
        .stderr(predicate::str::contains("in a directory that is in PATH"))
        .stderr(predicate::str::contains("export PATH="));
    assert!(!env.script().exists());
    assert!(!env.profile().exists());
}

#[test]
fn sets_up_zsh() {
    let env = Env::new();
    env.configure_with(&format!("zsh\n{}\ny\n", env.path("bin").display()))
        .success()
        .stdout(predicate::str::contains("source ~/.zshrc"))
        .stdout(predicate::str::contains("autoload -Uz compinit"));

    let script = env.path("bin/awsume.zsh");
    assert_eq!(read(&script), ZSH_SCRIPT);
    let script = script.display();
    assert_eq!(
        read(&env.path("home/.zshrc")),
        format!(
            "# >>> awsume-rs >>>\nsource {script}\n\
             alias awsume-rs='source {script}'\n# <<< awsume-rs <<<\n"
        )
    );
    assert!(!env.profile().exists());
}

#[test]
fn zsh_profile_follows_zdotdir() {
    let env = Env::new();
    let zdotdir = env.path("home/zsh");
    fs::create_dir(&zdotdir).unwrap();
    env.command()
        .env("ZDOTDIR", &zdotdir)
        .write_stdin(format!("zsh\n{}\ny\n", env.path("bin").display()))
        .assert()
        .success()
        .stdout(predicate::str::contains("source ~/zsh/.zshrc"));
    assert!(zdotdir.join(".zshrc").exists());
    assert!(!env.path("home/.zshrc").exists());
}

#[test]
fn changes_nothing_without_consent() {
    let env = Env::new();
    env.configure("n\n").success();
    env.configure("\n").success();
    env.configure("").failure();
    assert!(!env.script().exists());
    assert!(!env.profile().exists());
}

#[test]
fn second_run_has_nothing_to_change() {
    let env = Env::new();
    env.configure("y\n").success();
    let profile = read(&env.profile());

    // No answer to the confirmation: it must not be asked.
    env.configure("")
        .success()
        .stdout(predicate::str::contains("nothing to change"));
    assert_eq!(read(&env.profile()), profile);
}

#[test]
fn asks_again_for_unsupported_shell() {
    let env = Env::new();
    env.configure_with(&format!("fish\nbash\n{}\ny\n", env.path("bin").display()))
        .success()
        .stdout(predicate::str::contains("'fish' is not supported"));
    assert!(env.script().exists());
}

#[test]
fn expands_tilde_and_creates_directory() {
    let env = Env::new();
    env.configure_with("bash\n~/my bin\ny\n").success();
    assert!(env.path("home/my bin/awsume.bash").exists());
}

#[test]
fn keeps_manual_settings_and_warns() {
    let env = Env::new();
    let manual = "source /repo/awsume.bash\n";
    fs::write(env.profile(), manual).unwrap();
    env.configure("y\n")
        .success()
        .stdout(predicate::str::contains("  1: source /repo/awsume.bash"));
    assert!(read(&env.profile()).starts_with(manual));
}

#[test]
fn new_profile_keeps_loading_dot_profile() {
    let env = Env::new();
    fs::write(env.path("home/.profile"), "").unwrap();
    env.configure("y\n").success();
    assert!(read(&env.profile()).starts_with("source ~/.profile\n"));
}

#[test]
fn keeps_symlinked_profile() {
    let env = Env::new();
    let target = env.path("dotfile");
    fs::write(&target, "").unwrap();
    std::os::unix::fs::symlink(&target, env.profile()).unwrap();
    env.configure("y\n").success();
    assert!(env.profile().is_symlink());
    assert!(read(&target).contains("awsume-rs"));
}

#[test]
fn broken_block_is_an_error() {
    let env = Env::new();
    fs::write(env.profile(), "# >>> awsume-rs >>>\n").unwrap();
    env.configure("y\n").failure();
    assert!(!env.script().exists());
}

#[test]
fn uses_sudo_for_read_only_directory() {
    let env = Env::new();
    env.require_sudo(0);

    env.configure("n\n")
        .success()
        .stdout(predicate::str::contains("sudo install -m 0644"));
    assert!(!env.path("sudo.log").exists());

    env.configure("y\n").success();
    let log = read(&env.path("sudo.log"));
    assert!(log.starts_with("install -m 0644 "), "{log}");
    assert!(
        log.ends_with(&format!(" {}\n", env.script().display())),
        "{log}"
    );
    assert_eq!(log.lines().count(), 1);
    assert!(env.profile().exists());
}

#[test]
fn failed_sudo_leaves_profile_untouched() {
    let env = Env::new();
    env.require_sudo(1);
    env.configure("y\n").failure();
    assert!(!env.profile().exists());
}
