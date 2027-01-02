use clap::{Parser, ValueEnum};

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMode {
    /// Only show what is in the config files
    List,
    /// Also look up missing account IDs via STS (slow)
    More,
}

#[derive(Parser, Debug)]
#[command(
    name = "awsume-rs",
    version,
    about = "AWS profile session helper (Rust reimplementation of awsume)"
)]
pub struct AwsumeArgs {
    /// Target profile name
    pub profile: Option<String>,

    /// Show the commands to set the credentials (or to unset them with --unset)
    #[arg(short = 's', long = "show-commands")]
    pub show_commands: bool,

    /// Unset AWS environment variables
    #[arg(short = 'u', long = "unset")]
    pub unset: bool,

    /// List profiles; "more" also looks up missing account IDs via STS (slow)
    #[arg(
        short = 'l',
        long = "list-profiles",
        value_name = "more",
        num_args = 0..=1,
        default_missing_value = "list",
        hide_possible_values = true
    )]
    pub list_profiles: Option<ListMode>,

    /// Proxy URL for STS calls (socks://, socks5://, socks5h://, http://, https://).
    /// Falls back to ALL_PROXY / HTTPS_PROXY when omitted.
    #[arg(long = "proxy", value_name = "URL")]
    pub proxy: Option<String>,

    /// Restrict the assumed role to read-only access by passing the AWS managed
    /// ReadOnlyAccess policy as a session policy. Requires a role profile.
    #[arg(long = "read-only")]
    pub read_only: bool,

    /// MFA token code (6 digits) to use instead of prompting for it
    #[arg(long = "mfa-token", value_name = "mfa_token", value_parser = parse_mfa_token)]
    pub mfa_token: Option<String>,

    /// Internal: emit profile names for shell completion
    #[arg(long = "complete", hide = true)]
    pub complete: bool,

    /// Session name for the assumed role (RoleSessionName). In a role chain, only
    /// the final role uses it. Defaults to role_session_name in the profile, or
    /// the profile name.
    #[arg(long = "session-name", value_name = "session_name")]
    pub session_name: Option<String>,

    /// Duration for the assumed role session (DurationSeconds).
    /// Requires a role profile.
    #[arg(long = "role-duration", value_name="seconds", value_parser = clap::value_parser!(i32).range(900..=43200))]
    pub role_duration: Option<i32>,
}

fn parse_mfa_token(value: &str) -> Result<String, String> {
    if value.len() == 6 && value.bytes().all(|b| b.is_ascii_digit()) {
        Ok(value.to_string())
    } else {
        Err("must be 6 digits".into())
    }
}
