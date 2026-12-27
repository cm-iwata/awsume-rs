mod aws;
mod cli;
mod completion;
mod config;
mod credential_process;
mod error;
mod mfa;
mod output;
mod profile;
mod proxy;
mod resolve;

use anyhow::Result;
use clap::Parser;

use crate::aws::AwsSdkSts;
use crate::cli::AwsumeArgs;
use crate::mfa::TtyPrompt;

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

    let target = args.profile.as_deref().unwrap_or("default").to_string();
    let profiles = config::load_all()?;
    let sts = match proxy::resolve(args.proxy.as_deref())? {
        Some(p) => AwsSdkSts::with_http_client(proxy::http_client(&p)?),
        None => AwsSdkSts::new(),
    };
    let mfa_prompt = TtyPrompt;

    let creds = resolve::run(&target, &profiles, &sts, &mfa_prompt, args.read_only).await?;
    output::print_awsume(&creds);
    if args.show_commands {
        output::print_export_commands(&creds);
    }
    Ok(0)
}
