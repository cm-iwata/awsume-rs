use chrono::{DateTime, Utc};

use crate::aws::{AssumeRoleReq, GetSessionTokenReq, SourceCreds, StsClient, StsCredentials};
use crate::config::{ProfileMap, RawProfile};
use crate::credential_process;
use crate::error::AwsumeError;
use crate::mfa::MfaPrompt;
use crate::profile::{self, ProfileKind};

#[derive(Debug, Clone)]
pub struct ResolvedCredentials {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: Option<String>,
    pub region: Option<String>,
    pub target_profile: String,
    pub aws_profile: Option<String>,
    pub expiration: Option<DateTime<Utc>>,
}

impl ResolvedCredentials {
    fn from_sts(creds: StsCredentials, target: &str) -> Self {
        Self {
            access_key_id: creds.access_key_id,
            secret_access_key: creds.secret_access_key,
            session_token: creds.session_token,
            region: creds.region,
            target_profile: target.to_string(),
            aws_profile: None,
            expiration: creds.expiration,
        }
    }
}

pub async fn run(
    target: &str,
    profiles: &ProfileMap,
    sts: &dyn StsClient,
    mfa: &dyn MfaPrompt,
) -> Result<ResolvedCredentials, AwsumeError> {
    let chain = profile::get_role_chain(profiles, target)?;
    let region = profile::get_region(profiles, target);
    let mut current: Option<ResolvedCredentials> = None;

    for name in &chain {
        let p = &profiles[name];
        let kind = profile::classify(p);
        current = Some(match kind {
            ProfileKind::Static => resolve_static(p, name, target, region.clone())?,
            ProfileKind::StaticWithMfa => {
                resolve_static_with_mfa(p, name, target, region.clone(), sts, mfa).await?
            }
            ProfileKind::AssumeRole => {
                resolve_assume_role(
                    p,
                    name,
                    target,
                    region.clone(),
                    current.as_ref(),
                    sts,
                    mfa,
                )
                .await?
            }
            ProfileKind::CredentialProcess => {
                resolve_credential_process(p, name, target, region.clone(), sts, mfa).await?
            }
        });
    }

    current.ok_or_else(|| AwsumeError::InvalidProfile {
        name: target.to_string(),
        reason: "empty role chain".into(),
    })
}

fn resolve_static(
    profile: &RawProfile,
    name: &str,
    target: &str,
    region: Option<String>,
) -> Result<ResolvedCredentials, AwsumeError> {
    let ak = profile
        .get("aws_access_key_id")
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "missing aws_access_key_id".into(),
        })?;
    let sk = profile
        .get("aws_secret_access_key")
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "missing aws_secret_access_key".into(),
        })?;
    let effective_region = region.or_else(|| profile.get("region").map(String::from));
    Ok(ResolvedCredentials {
        access_key_id: ak.to_string(),
        secret_access_key: sk.to_string(),
        session_token: profile.get("aws_session_token").map(String::from),
        region: effective_region,
        target_profile: target.to_string(),
        aws_profile: None,
        expiration: None,
    })
}

async fn resolve_static_with_mfa(
    profile: &RawProfile,
    name: &str,
    target: &str,
    region: Option<String>,
    sts: &dyn StsClient,
    mfa: &dyn MfaPrompt,
) -> Result<ResolvedCredentials, AwsumeError> {
    let ak = profile
        .get("aws_access_key_id")
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "missing aws_access_key_id".into(),
        })?;
    let sk = profile
        .get("aws_secret_access_key")
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "missing aws_secret_access_key".into(),
        })?;
    let serial = profile
        .get("mfa_serial")
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "missing mfa_serial".into(),
        })?
        .to_string();
    let token = mfa.prompt(&serial)?;
    let effective_region = region.or_else(|| profile.get("region").map(String::from));
    let sts_creds = sts
        .get_session_token(GetSessionTokenReq {
            source: SourceCreds {
                access_key_id: ak.to_string(),
                secret_access_key: sk.to_string(),
                session_token: None,
            },
            mfa_serial: serial,
            mfa_token: token,
            duration_seconds: None,
            region: effective_region,
        })
        .await?;
    Ok(ResolvedCredentials::from_sts(sts_creds, target))
}

async fn resolve_assume_role(
    profile: &RawProfile,
    name: &str,
    target: &str,
    region: Option<String>,
    previous: Option<&ResolvedCredentials>,
    sts: &dyn StsClient,
    mfa: &dyn MfaPrompt,
) -> Result<ResolvedCredentials, AwsumeError> {
    let role_arn = profile
        .get("role_arn")
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "missing role_arn".into(),
        })?
        .to_string();
    let source = previous
        .map(|c| SourceCreds {
            access_key_id: c.access_key_id.clone(),
            secret_access_key: c.secret_access_key.clone(),
            session_token: c.session_token.clone(),
        })
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "AssumeRole profile requires source credentials".into(),
        })?;

    let needs_mfa = profile.contains_key("mfa_serial")
        && previous.map_or(true, |c| c.session_token.is_none());
    let (mfa_serial, mfa_token) = if needs_mfa {
        let serial = profile.get("mfa_serial").unwrap().to_string();
        let token = mfa.prompt(&serial)?;
        (Some(serial), Some(token))
    } else {
        (None, None)
    };

    let effective_region = region.or_else(|| profile.get("region").map(String::from));
    let req = AssumeRoleReq {
        source,
        role_arn,
        session_name: profile::get_session_name(profile, name),
        external_id: profile::get_external_id(profile),
        duration_seconds: profile::get_duration_seconds(profile),
        mfa_serial,
        mfa_token,
        region: effective_region,
    };
    let sts_creds = sts.assume_role(req).await?;
    Ok(ResolvedCredentials::from_sts(sts_creds, target))
}

async fn resolve_credential_process(
    profile: &RawProfile,
    name: &str,
    target: &str,
    region: Option<String>,
    sts: &dyn StsClient,
    mfa: &dyn MfaPrompt,
) -> Result<ResolvedCredentials, AwsumeError> {
    let cmd = profile
        .get("credential_process")
        .ok_or_else(|| AwsumeError::InvalidProfile {
            name: name.to_string(),
            reason: "missing credential_process".into(),
        })?;
    let raw = credential_process::run(cmd, name)?;
    let effective_region = region.or_else(|| profile.get("region").map(String::from));

    if raw.expiration.is_some() {
        return Ok(ResolvedCredentials {
            access_key_id: raw.access_key_id,
            secret_access_key: raw.secret_access_key,
            session_token: raw.session_token,
            region: effective_region,
            target_profile: target.to_string(),
            aws_profile: None,
            expiration: raw.expiration,
        });
    }

    if let (Some(serial), None) = (profile.get("mfa_serial"), &raw.session_token) {
        let serial = serial.to_string();
        let token = mfa.prompt(&serial)?;
        let sts_creds = sts
            .get_session_token(GetSessionTokenReq {
                source: SourceCreds {
                    access_key_id: raw.access_key_id,
                    secret_access_key: raw.secret_access_key,
                    session_token: None,
                },
                mfa_serial: serial,
                mfa_token: token,
                duration_seconds: None,
                region: effective_region,
            })
            .await?;
        return Ok(ResolvedCredentials::from_sts(sts_creds, target));
    }

    Ok(ResolvedCredentials {
        access_key_id: raw.access_key_id,
        secret_access_key: raw.secret_access_key,
        session_token: raw.session_token,
        region: effective_region,
        target_profile: target.to_string(),
        aws_profile: None,
        expiration: None,
    })
}
