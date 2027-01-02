mod aws;
mod cli;
mod completion;
mod config;
mod credential_process;
mod error;
mod list;
mod mfa;
mod output;
mod profile;
mod proxy;
mod resolve;

use anyhow::Result;
use clap::Parser;

use crate::aws::{AwsSdkSts, StsClient};
use crate::cli::{AwsumeArgs, ListMode};
use crate::mfa::{FixedToken, MfaPrompt, TtyPrompt};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let exit_code = match run().await {
        Ok(code) => code,
        Err(err) => {
            eprintln!("awsume: {:#}", err);
            1
        }
    };
    std::process::exit(exit_code);
}

async fn run() -> Result<i32> {
    let args = AwsumeArgs::parse();

    if args.complete {
        completion::print_profile_names()?;
        return Ok(0);
    }

    if args.unset {
        output::print_unset();
        if args.show_commands {
            output::print_unset_commands();
        }
        return Ok(0);
    }

    if let Some(mode) = args.list_profiles {
        let profiles = config::load_all()?;
        let sts = match mode {
            ListMode::List => None,
            ListMode::More => Some(build_sts(args.proxy.as_deref())?),
        };
        list::print_profiles(&profiles, sts.as_ref().map(|s| s as &dyn StsClient)).await;
        return Ok(0);
    }

    let target = args.profile.as_deref().unwrap_or("default").to_string();
    let profiles = config::load_all()?;
    let sts = build_sts(args.proxy.as_deref())?;
    let mfa_prompt: Box<dyn MfaPrompt> = match args.mfa_token {
        Some(token) => Box::new(FixedToken(token)),
        None => Box::new(TtyPrompt),
    };

    let creds = resolve::run(
        &target,
        &profiles,
        &sts,
        mfa_prompt.as_ref(),
        args.read_only,
        args.session_name,
        args.role_duration,
    )
    .await?;
    output::print_awsume(&creds);
    if args.show_commands {
        output::print_export_commands(&creds);
    }
    Ok(0)
}

fn build_sts(proxy: Option<&str>) -> Result<AwsSdkSts> {
    Ok(match proxy::resolve(proxy)? {
        Some(p) => AwsSdkSts::with_http_client(proxy::http_client(&p)?),
        None => AwsSdkSts::new(),
    })
}
