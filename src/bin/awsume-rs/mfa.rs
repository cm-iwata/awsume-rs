use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};

use crate::error::AwsumeError;

pub trait MfaPrompt: Send + Sync {
    fn prompt(&self, mfa_serial: &str) -> Result<String, AwsumeError>;
}

pub struct TtyPrompt;

impl MfaPrompt for TtyPrompt {
    fn prompt(&self, mfa_serial: &str) -> Result<String, AwsumeError> {
        let mut stderr = std::io::stderr();
        write!(stderr, "Enter MFA token for {}: ", mfa_serial)
            .map_err(|e| AwsumeError::Mfa(e.to_string()))?;
        stderr.flush().ok();

        let tty = OpenOptions::new()
            .read(true)
            .open("/dev/tty")
            .map_err(|e| AwsumeError::Mfa(format!("cannot open /dev/tty: {}", e)))?;
        let mut reader = BufReader::new(tty);
        let mut buf = String::new();
        reader
            .read_line(&mut buf)
            .map_err(|e| AwsumeError::Mfa(e.to_string()))?;
        let token = buf.trim().to_string();
        if token.is_empty() {
            return Err(AwsumeError::Mfa("empty MFA token".into()));
        }
        Ok(token)
    }
}

/// Answers with the token given on the command line (`--mfa-token`).
pub struct FixedToken(pub String);

impl MfaPrompt for FixedToken {
    fn prompt(&self, _mfa_serial: &str) -> Result<String, AwsumeError> {
        Ok(self.0.clone())
    }
}
