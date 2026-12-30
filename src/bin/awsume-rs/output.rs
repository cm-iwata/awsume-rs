use crate::resolve::ResolvedCredentials;

const NONE_LITERAL: &str = "None";

/// Every variable managed by the shell wrapper; keep in sync with
/// `shell_scripts/awsume.bash` and `shell_scripts/awsume.zsh`.
const MANAGED_VARS: [&str; 10] = [
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_REGION",
    "AWS_DEFAULT_REGION",
    "AWS_PROFILE",
    "AWS_DEFAULT_PROFILE",
    "AWSUME_EXPIRATION",
    "AWSUME_PROFILE",
    "AWSUME_COMMAND",
];

pub fn print_awsume(creds: &ResolvedCredentials) {
    println!("{}", format_awsume_line(creds));
}

pub fn print_unset() {
    println!("Unset []");
}

/// Prints the `export` commands after the marker line. The shell wrapper parses
/// only the first line and echoes the rest to the user.
pub fn print_export_commands(creds: &ResolvedCredentials) {
    println!("{}", format_export_commands(creds));
}

pub fn print_unset_commands() {
    println!("{}", format_unset_commands());
}

pub fn format_export_commands(creds: &ResolvedCredentials) -> String {
    let expiration = format_expiration(creds);
    let region = creds.region.as_deref();
    let aws_profile = creds.aws_profile.as_deref();
    [
        ("AWS_ACCESS_KEY_ID", Some(creds.access_key_id.as_str())),
        (
            "AWS_SECRET_ACCESS_KEY",
            Some(creds.secret_access_key.as_str()),
        ),
        ("AWS_SESSION_TOKEN", creds.session_token.as_deref()),
        ("AWS_REGION", region),
        ("AWS_DEFAULT_REGION", region),
        ("AWSUME_PROFILE", Some(creds.target_profile.as_str())),
        ("AWS_PROFILE", aws_profile),
        ("AWS_DEFAULT_PROFILE", aws_profile),
        ("AWSUME_EXPIRATION", expiration.as_deref()),
    ]
    .into_iter()
    // Quoted because the output is meant to be pasted into another shell.
    .filter_map(|(name, value)| Some(format!("export {}={}", name, shell_words::quote(value?))))
    .collect::<Vec<_>>()
    .join("\n")
}

pub fn format_unset_commands() -> String {
    MANAGED_VARS
        .map(|name| format!("unset {}", name))
        .join("\n")
}

fn format_expiration(creds: &ResolvedCredentials) -> Option<String> {
    creds
        .expiration
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

pub fn format_awsume_line(creds: &ResolvedCredentials) -> String {
    let expiration = format_expiration(creds);
    format!(
        "Awsume {} {} {} {} {} {} {}",
        escape(&creds.access_key_id),
        escape(&creds.secret_access_key),
        opt(&creds.session_token),
        opt(&creds.region),
        escape(&creds.target_profile),
        opt(&creds.aws_profile),
        opt(&expiration),
    )
}

fn opt(value: &Option<String>) -> String {
    match value {
        Some(v) => escape(v),
        None => NONE_LITERAL.to_string(),
    }
}

fn escape(value: &str) -> String {
    if value.chars().any(char::is_whitespace) {
        panic!("awsume output field contains whitespace: {:?}", value);
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample(
        session: Option<&str>,
        region: Option<&str>,
        expiration: bool,
    ) -> ResolvedCredentials {
        ResolvedCredentials {
            access_key_id: "AKIA".to_string(),
            secret_access_key: "SK".to_string(),
            session_token: session.map(str::to_string),
            region: region.map(str::to_string),
            target_profile: "foo".to_string(),
            aws_profile: None,
            expiration: if expiration {
                Some(chrono::Utc.with_ymd_and_hms(2030, 1, 2, 3, 4, 5).unwrap())
            } else {
                None
            },
        }
    }

    #[test]
    fn formats_full_line() {
        let creds = sample(Some("ST"), Some("ap-northeast-1"), true);
        let line = format_awsume_line(&creds);
        assert_eq!(
            line,
            "Awsume AKIA SK ST ap-northeast-1 foo None 2030-01-02T03:04:05Z"
        );
    }

    #[test]
    fn formats_with_none_fields() {
        let creds = sample(None, None, false);
        let line = format_awsume_line(&creds);
        assert_eq!(line, "Awsume AKIA SK None None foo None None");
    }

    #[test]
    fn formats_export_commands() {
        let creds = sample(Some("ST"), Some("ap-northeast-1"), true);
        assert_eq!(
            format_export_commands(&creds),
            "export AWS_ACCESS_KEY_ID=AKIA\n\
             export AWS_SECRET_ACCESS_KEY=SK\n\
             export AWS_SESSION_TOKEN=ST\n\
             export AWS_REGION=ap-northeast-1\n\
             export AWS_DEFAULT_REGION=ap-northeast-1\n\
             export AWSUME_PROFILE=foo\n\
             export AWSUME_EXPIRATION=2030-01-02T03:04:05Z"
        );
    }

    #[test]
    fn export_commands_quote_shell_metacharacters() {
        let mut creds = sample(None, None, false);
        creds.target_profile = "a$(id)".to_string();
        assert!(format_export_commands(&creds).ends_with("export AWSUME_PROFILE='a$(id)'"));
    }

    #[test]
    #[should_panic(expected = "whitespace")]
    fn rejects_whitespace_in_field() {
        let mut creds = sample(None, None, false);
        creds.access_key_id = "AK IA".to_string();
        format_awsume_line(&creds);
    }
}
