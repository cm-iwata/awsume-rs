use thiserror::Error;

#[derive(Error, Debug)]
pub enum AwsumeError {
    #[error("profile '{0}' not found")]
    ProfileNotFound(String),

    #[error("invalid profile '{name}': {reason}")]
    InvalidProfile { name: String, reason: String },

    #[error("circular role chain at profile '{0}'")]
    CircularRoleChain(String),

    #[error("credential_process failed: {0}")]
    CredentialProcess(String),

    #[error("MFA input error: {0}")]
    Mfa(String),

    #[error("AWS STS error: {0}")]
    Sts(String),

    #[error("proxy configuration error: {0}")]
    Proxy(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("INI parse error: {0}")]
    Ini(String),
}

impl From<ini::Error> for AwsumeError {
    fn from(value: ini::Error) -> Self {
        AwsumeError::Ini(value.to_string())
    }
}

impl From<ini::ParseError> for AwsumeError {
    fn from(value: ini::ParseError) -> Self {
        AwsumeError::Ini(value.to_string())
    }
}
