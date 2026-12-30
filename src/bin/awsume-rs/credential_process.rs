use std::path::PathBuf;
use std::process::Command;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::error::AwsumeError;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CredentialProcessOutput {
    pub access_key_id: String,
    pub secret_access_key: String,
    #[serde(default)]
    pub session_token: Option<String>,
    #[serde(default)]
    pub expiration: Option<DateTime<Utc>>,
}

pub fn run(command_line: &str, profile_name: &str) -> Result<CredentialProcessOutput, AwsumeError> {
    let parts = shell_words::split(command_line)
        .map_err(|e| AwsumeError::CredentialProcess(format!("invalid command: {}", e)))?;
    if parts.is_empty() {
        return Err(AwsumeError::CredentialProcess("empty command".into()));
    }
    let target = expand_user(&parts[0]);

    let output = Command::new(&target)
        .args(&parts[1..])
        .env("AWS_PROFILE", profile_name)
        .output()
        .map_err(|e| {
            AwsumeError::CredentialProcess(format!("failed to spawn '{}': {}", target.display(), e))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let message = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            "no output from process".to_string()
        };
        return Err(AwsumeError::CredentialProcess(message));
    }

    parse_output(&String::from_utf8_lossy(&output.stdout))
}

pub fn parse_output(raw: &str) -> Result<CredentialProcessOutput, AwsumeError> {
    serde_json::from_str::<CredentialProcessOutput>(raw)
        .map_err(|e| AwsumeError::CredentialProcess(format!("invalid JSON: {}", e)))
}

fn expand_user(path: &str) -> PathBuf {
    if let Some(stripped) = path.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(stripped);
        }
    }
    PathBuf::from(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_output() {
        let raw = r#"{"Version":1,"AccessKeyId":"AKIA","SecretAccessKey":"SK","SessionToken":"ST","Expiration":"2030-01-01T00:00:00Z"}"#;
        let out = parse_output(raw).unwrap();
        assert_eq!(out.access_key_id, "AKIA");
        assert_eq!(out.secret_access_key, "SK");
        assert_eq!(out.session_token.as_deref(), Some("ST"));
        assert!(out.expiration.is_some());
    }

    #[test]
    fn parses_without_expiration() {
        let raw = r#"{"AccessKeyId":"AKIA","SecretAccessKey":"SK"}"#;
        let out = parse_output(raw).unwrap();
        assert!(out.expiration.is_none());
        assert!(out.session_token.is_none());
    }

    #[test]
    fn rejects_invalid_json() {
        assert!(parse_output("not json").is_err());
    }
}
