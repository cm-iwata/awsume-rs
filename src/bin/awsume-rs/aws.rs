use async_trait::async_trait;
use aws_config::BehaviorVersion;
use aws_credential_types::Credentials;
use aws_credential_types::provider::SharedCredentialsProvider;
use aws_sdk_sts::config::Region;
use aws_sdk_sts::types::PolicyDescriptorType;
use aws_smithy_runtime_api::client::http::SharedHttpClient;
use aws_smithy_types::error::display::DisplayErrorContext;
use chrono::{DateTime, Utc};

use crate::error::AwsumeError;

#[derive(Debug, Clone)]
pub struct SourceCreds {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AssumeRoleReq {
    pub source: SourceCreds,
    pub role_arn: String,
    pub session_name: String,
    pub external_id: Option<String>,
    pub duration_seconds: Option<i32>,
    pub mfa_serial: Option<String>,
    pub mfa_token: Option<String>,
    /// Managed policy ARNs passed as session policies (`PolicyArns`).
    pub policy_arns: Vec<String>,
    pub region: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GetSessionTokenReq {
    pub source: SourceCreds,
    pub mfa_serial: String,
    pub mfa_token: String,
    pub duration_seconds: Option<i32>,
    pub region: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GetCallerIdentityReq {
    pub source: SourceCreds,
    pub region: String,
}

#[derive(Debug, Clone)]
pub struct StsCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
    pub region: Option<String>,
    pub expiration: Option<DateTime<Utc>>,
}

#[async_trait]
pub trait StsClient: Send + Sync {
    async fn assume_role(&self, req: AssumeRoleReq) -> Result<StsCredentials, AwsumeError>;
    async fn get_session_token(
        &self,
        req: GetSessionTokenReq,
    ) -> Result<StsCredentials, AwsumeError>;
    /// Returns the ID of the account the credentials belong to.
    async fn get_caller_identity(&self, req: GetCallerIdentityReq) -> Result<String, AwsumeError>;
}

pub struct AwsSdkSts {
    http_client: Option<SharedHttpClient>,
}

impl AwsSdkSts {
    pub fn new() -> Self {
        Self { http_client: None }
    }

    /// Use a custom HTTP client (e.g. one routed through a proxy) for STS calls.
    pub fn with_http_client(http_client: SharedHttpClient) -> Self {
        Self {
            http_client: Some(http_client),
        }
    }

    async fn build_client(
        &self,
        source: &SourceCreds,
        region: Option<&str>,
    ) -> aws_sdk_sts::Client {
        let creds = Credentials::new(
            source.access_key_id.clone(),
            source.secret_access_key.clone(),
            source.session_token.clone(),
            None,
            "awsume-rs",
        );
        let mut builder = aws_config::defaults(BehaviorVersion::latest())
            .credentials_provider(SharedCredentialsProvider::new(creds));
        if let Some(r) = region {
            builder = builder.region(Region::new(r.to_string()));
        }
        if let Some(client) = &self.http_client {
            builder = builder.http_client(client.clone());
        }
        let config = builder.load().await;
        aws_sdk_sts::Client::new(&config)
    }
}

impl Default for AwsSdkSts {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl StsClient for AwsSdkSts {
    async fn assume_role(&self, req: AssumeRoleReq) -> Result<StsCredentials, AwsumeError> {
        let client = self.build_client(&req.source, req.region.as_deref()).await;
        let mut builder = client
            .assume_role()
            .role_arn(&req.role_arn)
            .role_session_name(pad_session_name(&req.session_name));
        builder = builder.set_external_id(req.external_id.clone());
        builder = builder.set_duration_seconds(req.duration_seconds);
        if let Some(serial) = req.mfa_serial.clone() {
            builder = builder.serial_number(serial);
        }
        if let Some(token) = req.mfa_token.clone() {
            builder = builder.token_code(token);
        }
        for arn in &req.policy_arns {
            builder = builder.policy_arns(PolicyDescriptorType::builder().arn(arn).build());
        }
        let response = builder
            .send()
            .await
            .map_err(|e| AwsumeError::Sts(format_sdk_error(&e)))?;
        let creds = response
            .credentials()
            .ok_or_else(|| AwsumeError::Sts("AssumeRole returned no credentials".into()))?;
        Ok(convert_credentials(creds, req.region))
    }

    async fn get_session_token(
        &self,
        req: GetSessionTokenReq,
    ) -> Result<StsCredentials, AwsumeError> {
        let client = self.build_client(&req.source, req.region.as_deref()).await;
        let response = client
            .get_session_token()
            .serial_number(req.mfa_serial.clone())
            .token_code(req.mfa_token.clone())
            .set_duration_seconds(req.duration_seconds)
            .send()
            .await
            .map_err(|e| AwsumeError::Sts(format_sdk_error(&e)))?;
        let creds = response
            .credentials()
            .ok_or_else(|| AwsumeError::Sts("GetSessionToken returned no credentials".into()))?;
        Ok(convert_credentials(creds, req.region))
    }

    async fn get_caller_identity(&self, req: GetCallerIdentityReq) -> Result<String, AwsumeError> {
        let client = self.build_client(&req.source, Some(&req.region)).await;
        let response = client
            .get_caller_identity()
            .send()
            .await
            .map_err(|e| AwsumeError::Sts(format_sdk_error(&e)))?;
        response
            .account()
            .map(str::to_string)
            .ok_or_else(|| AwsumeError::Sts("GetCallerIdentity returned no account".into()))
    }
}

fn convert_credentials(
    creds: &aws_sdk_sts::types::Credentials,
    region: Option<String>,
) -> StsCredentials {
    let expiration = DateTime::<Utc>::from_timestamp(creds.expiration().secs(), 0);
    StsCredentials {
        access_key_id: creds.access_key_id().to_string(),
        secret_access_key: creds.secret_access_key().to_string(),
        session_token: Some(creds.session_token().to_string()),
        region,
        expiration,
    }
}

fn pad_session_name(name: &str) -> String {
    if name.len() < 2 {
        format!("_{}_", name)
    } else {
        name.to_string()
    }
}

/// `SdkError`'s own `Display` is only a category such as "service error"; the
/// useful details (error code, message, request id) are in its source chain.
fn format_sdk_error<E: std::error::Error>(e: &E) -> String {
    DisplayErrorContext(e).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_http_client::test_util::{ReplayEvent, StaticReplayClient};
    use aws_smithy_types::body::SdkBody;

    /// STS client whose HTTP layer is replaced by a canned response; no network
    /// or AWS config files are involved.
    fn mock_client(status: u16, body: &'static str) -> aws_sdk_sts::Client {
        let http_client = StaticReplayClient::new(vec![ReplayEvent::new(
            http::Request::builder().body(SdkBody::empty()).unwrap(),
            http::Response::builder()
                .status(status)
                .body(SdkBody::from(body))
                .unwrap(),
        )]);
        let config = aws_sdk_sts::Config::builder()
            .behavior_version(BehaviorVersion::latest())
            .region(Region::new("us-east-1"))
            .credentials_provider(Credentials::new("AK", "SK", None, None, "test"))
            .http_client(http_client)
            .build();
        aws_sdk_sts::Client::from_conf(config)
    }

    #[tokio::test]
    async fn sdk_error_includes_service_error_details() {
        let client = mock_client(
            403,
            "<ErrorResponse><Error><Type>Sender</Type><Code>AccessDenied</Code>\
             <Message>not authorized to perform: sts:AssumeRole</Message></Error>\
             <RequestId>req-123</RequestId></ErrorResponse>",
        );

        let err = client
            .assume_role()
            .role_arn("arn:aws:iam::123456789012:role/Admin")
            .role_session_name("test")
            .send()
            .await
            .unwrap_err();
        let message = format_sdk_error(&err);

        for expected in [
            "AccessDenied",
            "not authorized to perform: sts:AssumeRole",
            "req-123",
        ] {
            assert!(message.contains(expected), "{expected:?} not in {message}");
        }
    }
}
