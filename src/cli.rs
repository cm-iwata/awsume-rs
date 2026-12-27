use clap::Parser;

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

    /// Proxy URL for STS calls (socks://, socks5://, socks5h://, http://, https://).
    /// Falls back to ALL_PROXY / HTTPS_PROXY when omitted.
    #[arg(long = "proxy", value_name = "URL")]
    pub proxy: Option<String>,

    /// Restrict the assumed role to read-only access by passing the AWS managed
    /// ReadOnlyAccess policy as a session policy. Requires a role profile.
    #[arg(long = "read-only")]
    pub read_only: bool,

    /// Internal: emit profile names for shell completion
    #[arg(long = "complete", hide = true)]
    pub complete: bool,
}
