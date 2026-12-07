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

    /// Unset AWS environment variables
    #[arg(short = 'u', long = "unset")]
    pub unset: bool,

    /// Proxy URL for STS calls (socks://, socks5://, socks5h://, http://, https://).
    /// Falls back to ALL_PROXY / HTTPS_PROXY when omitted.
    #[arg(long = "proxy", value_name = "URL")]
    pub proxy: Option<String>,

    /// Internal: emit profile names for shell completion
    #[arg(long = "complete", hide = true)]
    pub complete: bool,
}
