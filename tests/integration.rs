use assert_cmd::Command;
use predicates::prelude::*;
use std::io::Write;
use tempfile::NamedTempFile;

fn write_file(content: &str) -> NamedTempFile {
    let mut f = NamedTempFile::new().expect("tempfile");
    f.write_all(content.as_bytes()).expect("write");
    f
}

fn awsume_cmd() -> Command {
    let mut cmd = Command::cargo_bin("awsume-rs").expect("binary built");
    cmd.env_remove("AWS_PROFILE")
        .env_remove("AWS_DEFAULT_PROFILE")
        .env_remove("AWS_ACCESS_KEY_ID")
        .env_remove("AWS_SECRET_ACCESS_KEY")
        .env_remove("AWS_SESSION_TOKEN")
        .env_remove("AWS_REGION")
        .env_remove("AWS_DEFAULT_REGION")
        .env_remove("ALL_PROXY")
        .env_remove("all_proxy")
        .env_remove("HTTPS_PROXY")
        .env_remove("https_proxy");
    cmd
}

#[test]
fn unset_outputs_unset_marker() {
    awsume_cmd()
        .arg("--unset")
        .assert()
        .success()
        .stdout(predicate::eq("Unset []\n"));
}

#[test]
fn complete_lists_profile_names() {
    let credentials =
        write_file("[default]\naws_access_key_id = AKIA\naws_secret_access_key = SK\n");
    let config =
        write_file("[profile foo]\nregion = us-west-2\n[profile bar]\nregion = us-east-1\n");

    awsume_cmd()
        .env("AWS_SHARED_CREDENTIALS_FILE", credentials.path())
        .env("AWS_CONFIG_FILE", config.path())
        .arg("--complete")
        .assert()
        .success()
        .stdout(predicate::str::contains("default"))
        .stdout(predicate::str::contains("foo"))
        .stdout(predicate::str::contains("bar"));
}

#[test]
fn static_profile_emits_awsume_line() {
    let credentials = write_file(
        "[default]\naws_access_key_id = AKIASTATIC\naws_secret_access_key = SECRETKEY\n",
    );
    let config = write_file("[profile default]\nregion = ap-northeast-1\n");

    awsume_cmd()
        .env("AWS_SHARED_CREDENTIALS_FILE", credentials.path())
        .env("AWS_CONFIG_FILE", config.path())
        .arg("default")
        .assert()
        .success()
        .stdout(predicate::eq(
            "Awsume AKIASTATIC SECRETKEY None ap-northeast-1 default None None\n",
        ));
}

#[test]
fn missing_profile_errors() {
    let credentials = write_file("[default]\naws_access_key_id = AK\naws_secret_access_key = SK\n");
    let config = write_file("");

    awsume_cmd()
        .env("AWS_SHARED_CREDENTIALS_FILE", credentials.path())
        .env("AWS_CONFIG_FILE", config.path())
        .arg("nope")
        .assert()
        .failure()
        .stderr(predicate::str::contains("not found"));
}

#[test]
fn help_lists_proxy_flag() {
    awsume_cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--proxy <URL>"));
}

#[test]
fn unsupported_proxy_scheme_errors() {
    let credentials = write_file("[default]\naws_access_key_id = AK\naws_secret_access_key = SK\n");
    let config = write_file("");

    awsume_cmd()
        .env("AWS_SHARED_CREDENTIALS_FILE", credentials.path())
        .env("AWS_CONFIG_FILE", config.path())
        .args(["--proxy", "ftp://proxy:21", "default"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("unsupported proxy scheme"));
}

#[test]
fn read_only_rejects_profile_without_role() {
    let credentials = write_file("[default]\naws_access_key_id = AK\naws_secret_access_key = SK\n");
    let config = write_file("");

    awsume_cmd()
        .env("AWS_SHARED_CREDENTIALS_FILE", credentials.path())
        .env("AWS_CONFIG_FILE", config.path())
        .args(["--read-only", "default"])
        .assert()
        .failure()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("--read-only requires"));
}

#[test]
fn show_commands_emits_exports_after_marker_line() {
    let credentials = write_file(
        "[default]\naws_access_key_id = AKIASTATIC\naws_secret_access_key = SECRETKEY\n",
    );
    let config = write_file("[profile default]\nregion = ap-northeast-1\n");

    for flag in ["-s", "--show-commands"] {
        awsume_cmd()
            .env("AWS_SHARED_CREDENTIALS_FILE", credentials.path())
            .env("AWS_CONFIG_FILE", config.path())
            .args(["default", flag])
            .assert()
            .success()
            .stdout(predicate::eq(
                "Awsume AKIASTATIC SECRETKEY None ap-northeast-1 default None None\n\
                 export AWS_ACCESS_KEY_ID=AKIASTATIC\n\
                 export AWS_SECRET_ACCESS_KEY=SECRETKEY\n\
                 export AWS_REGION=ap-northeast-1\n\
                 export AWS_DEFAULT_REGION=ap-northeast-1\n\
                 export AWSUME_PROFILE=default\n",
            ));
    }
}

#[test]
fn unset_with_show_commands_emits_unset_commands() {
    awsume_cmd()
        .arg("-us")
        .assert()
        .success()
        .stdout(predicate::str::starts_with(
            "Unset []\nunset AWS_ACCESS_KEY_ID\n",
        ))
        .stdout(predicate::str::ends_with("unset AWSUME_COMMAND\n"));
}

#[test]
fn list_profiles_prints_table() {
    let credentials = write_file("[default]\naws_access_key_id = AK\naws_secret_access_key = SK\n");
    let config = write_file(
        "[profile admin]\nrole_arn = arn:aws:iam::123456789012:role/Admin\n\
         source_profile = default\nregion = ap-northeast-1\n",
    );

    for args in [&["-l"][..], &["--list-profiles"], &["-l", "list"]] {
        awsume_cmd()
            .env("AWS_SHARED_CREDENTIALS_FILE", credentials.path())
            .env("AWS_CONFIG_FILE", config.path())
            .args(args)
            .assert()
            .success()
            .stdout(predicate::str::starts_with("Listing...\n\n==="))
            .stdout(predicate::str::ends_with(
                "\nPROFILE  TYPE  SOURCE   MFA?  REGION          PARTITION  ACCOUNT\n\
                 admin    Role  default  No    ap-northeast-1  aws        123456789012\n\
                 default  User  None     No    None            ?          Unavailable\n",
            ));
    }
}

#[test]
fn list_profiles_rejects_unknown_mode() {
    awsume_cmd()
        .args(["-l", "foo"])
        .assert()
        .failure()
        .stdout(predicate::str::is_empty());
}

#[test]
fn malformed_mfa_token_is_rejected() {
    for token in ["", "12345", "1234567", "12345a"] {
        awsume_cmd()
            .args(["default", "--mfa-token", token])
            .assert()
            .failure()
            .stdout(predicate::str::is_empty())
            .stderr(predicate::str::contains("--mfa-token"));
    }
}

#[test]
fn role_duration_out_of_range_is_rejected() {
    for value in ["899", "43201"] {
        awsume_cmd()
            .args(["some-role", "--role-duration", value])
            .assert()
            .failure()
            .stderr(predicate::str::contains("is not in 900..=43200"));
    }
}
