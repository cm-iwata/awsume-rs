use chrono::{DateTime, Utc};

use crate::aws::{AssumeRoleReq, GetSessionTokenReq, SourceCreds, StsClient, StsCredentials};
use crate::config::{ProfileMap, RawProfile};
use crate::credential_process;
use crate::error::AwsumeError;
use crate::mfa::MfaPrompt;
use crate::profile::{self, ProfileKind};

const READ_ONLY_POLICY_ARN: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";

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
    read_only: bool,
    session_name: Option<String>,
    role_duration: Option<i32>,
) -> Result<ResolvedCredentials, AwsumeError> {
    let chain = profile::get_role_chain(profiles, target)?;
    // Without an AssumeRole call there is nothing to attach the policy to; fail
    // rather than silently handing out unrestricted credentials.
    if read_only && profile::classify(&profiles[target]) != ProfileKind::AssumeRole {
        return Err(AwsumeError::InvalidProfile {
            name: target.to_string(),
            reason: "--read-only requires a profile with role_arn".into(),
        });
    }
    if role_duration.is_some() && profile::classify(&profiles[target]) != ProfileKind::AssumeRole {
        return Err(AwsumeError::InvalidProfile {
            name: target.to_string(),
            reason: "--role-duration requires a profile with role_arn".into(),
        });
    }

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
                // Only the final hop is restricted: ReadOnlyAccess does not allow
                // sts:AssumeRole, so intermediate roles could not continue the chain.
                let policy_arns = if read_only && name == target {
                    vec![READ_ONLY_POLICY_ARN.to_string()]
                } else {
                    Vec::new()
                };
                resolve_assume_role(
                    p,
                    name,
                    target,
                    region.clone(),
                    current.as_ref(),
                    policy_arns,
                    sts,
                    mfa,
                    // Intermediate roles keep their configured name, which their
                    // trust policies may require via sts:RoleSessionName.
                    session_name.clone().filter(|_| name == target),
                    role_duration.filter(|_| name == target),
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
    policy_arns: Vec<String>,
    sts: &dyn StsClient,
    mfa: &dyn MfaPrompt,
    session_name: Option<String>,
    role_duration: Option<i32>,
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

    let needs_mfa =
        profile.contains_key("mfa_serial") && previous.map_or(true, |c| c.session_token.is_none());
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
        session_name: session_name.unwrap_or_else(|| profile::get_session_name(profile, name)),
        external_id: profile::get_external_id(profile),
        duration_seconds: role_duration.or_else(|| profile::get_duration_seconds(profile)),
        mfa_serial,
        mfa_token,
        policy_arns,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aws::GetCallerIdentityReq;
    use crate::config::parse_ini_str;
    use async_trait::async_trait;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeSts {
        /// Each AssumeRole request, in call order.
        calls: Mutex<Vec<AssumeRoleReq>>,
    }

    #[async_trait]
    impl StsClient for FakeSts {
        async fn assume_role(&self, req: AssumeRoleReq) -> Result<StsCredentials, AwsumeError> {
            self.calls.lock().unwrap().push(req.clone());
            Ok(StsCredentials {
                access_key_id: "AK".into(),
                secret_access_key: "SK".into(),
                session_token: Some("ST".into()),
                region: req.region,
                expiration: None,
            })
        }

        async fn get_session_token(
            &self,
            _req: GetSessionTokenReq,
        ) -> Result<StsCredentials, AwsumeError> {
            unreachable!("no MFA profiles in these tests")
        }

        async fn get_caller_identity(
            &self,
            _req: GetCallerIdentityReq,
        ) -> Result<String, AwsumeError> {
            unreachable!("resolving never looks up the caller identity")
        }
    }

    struct NoMfa;

    impl MfaPrompt for NoMfa {
        fn prompt(&self, _mfa_serial: &str) -> Result<String, AwsumeError> {
            unreachable!("no MFA profiles in these tests")
        }
    }

    fn chain_profiles() -> ProfileMap {
        parse_ini_str(
            "[base]\naws_access_key_id = AK\naws_secret_access_key = SK\n\
             [mid]\nrole_arn = arn:mid\nsource_profile = base\n\
             [top]\nrole_arn = arn:top\nsource_profile = mid\n",
            false,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn read_only_restricts_only_the_final_role() {
        let sts = FakeSts::default();
        run("top", &chain_profiles(), &sts, &NoMfa, true, None, None)
            .await
            .unwrap();
        let calls = sts.calls.lock().unwrap();
        let got: Vec<_> = calls
            .iter()
            .map(|r| (r.role_arn.clone(), r.policy_arns.clone()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("arn:mid".to_string(), vec![]),
                (
                    "arn:top".to_string(),
                    vec!["arn:aws:iam::aws:policy/ReadOnlyAccess".to_string()]
                ),
            ]
        );
    }

    #[tokio::test]
    async fn no_policy_without_read_only() {
        let sts = FakeSts::default();
        run("top", &chain_profiles(), &sts, &NoMfa, false, None, None)
            .await
            .unwrap();
        let calls = sts.calls.lock().unwrap();
        assert!(calls.iter().all(|r| r.policy_arns.is_empty()));
    }

    #[tokio::test]
    async fn session_name_is_passed_to_assume_role() {
        let sts = FakeSts::default();
        let profile = parse_ini_str(
            "[base]\naws_access_key_id = AK\naws_secret_access_key = SK\n\
            [some-profile]\nrole_arn = arn:some\nsource_profile = base\n",
            false,
        );

        run(
            "some-profile",
            profile.as_ref().unwrap(),
            &sts,
            &NoMfa,
            false,
            Some("some-session-name".to_string()),
            None,
        )
        .await
        .unwrap();
        let calls = sts.calls.lock().unwrap();
        let names: Vec<_> = calls.iter().map(|r| r.session_name.as_str()).collect();
        assert_eq!(names, ["some-session-name"]);
    }

    #[tokio::test]
    async fn session_name_applies_only_to_the_final_role() {
        let sts = FakeSts::default();
        run(
            "top",
            &chain_profiles(),
            &sts,
            &NoMfa,
            false,
            Some("some-session-name".to_string()),
            None,
        )
        .await
        .unwrap();
        let calls = sts.calls.lock().unwrap();
        let names: Vec<_> = calls.iter().map(|r| r.session_name.as_str()).collect();
        assert_eq!(names, ["mid", "some-session-name"]);
    }

    #[tokio::test]
    async fn role_duration_is_passed_to_assume_role() {
        let sts = FakeSts::default();
        let profile = parse_ini_str(
            "[base]\naws_access_key_id = AK\naws_secret_access_key = SK\n\
            [some-profile]\nrole_arn = arn:some\nsource_profile = base\n",
            false,
        );

        run(
            "some-profile",
            profile.as_ref().unwrap(),
            &sts,
            &NoMfa,
            false,
            Some("some-session-name".to_string()),
            Some(900),
        )
        .await
        .unwrap();
        let calls = sts.calls.lock().unwrap();
        let durations: Vec<_> = calls.iter().map(|r| r.duration_seconds).collect();
        assert_eq!(durations, [Some(900)]);
    }

    #[tokio::test]
    async fn role_duration_applies_only_to_the_final_role() {
        let sts = FakeSts::default();
        run(
            "top",
            &chain_profiles(),
            &sts,
            &NoMfa,
            false,
            None,
            Some(900),
        )
        .await
        .unwrap();
        let calls = sts.calls.lock().unwrap();
        let durations: Vec<_> = calls.iter().map(|r| r.duration_seconds).collect();
        assert_eq!(durations, [None, Some(900)]);
    }

    #[tokio::test]
    async fn role_duration_overrides_duration_seconds_in_the_profile() {
        let profiles = parse_ini_str(
            "[base]\naws_access_key_id = AK\naws_secret_access_key = SK\n\
             [some-profile]\nrole_arn = arn:some\nsource_profile = base\n\
             duration_seconds = 1800\n",
            false,
        )
        .unwrap();

        for (role_duration, expected) in [(Some(900), Some(900)), (None, Some(1800))] {
            let sts = FakeSts::default();
            run(
                "some-profile",
                &profiles,
                &sts,
                &NoMfa,
                false,
                None,
                role_duration,
            )
            .await
            .unwrap();
            let calls = sts.calls.lock().unwrap();
            let durations: Vec<_> = calls.iter().map(|r| r.duration_seconds).collect();
            assert_eq!(durations, [expected]);
        }
    }

    #[tokio::test]
    async fn role_duration_requires_a_role_profile() {
        let sts = FakeSts::default();
        let err = run(
            "base",
            &chain_profiles(),
            &sts,
            &NoMfa,
            false,
            None,
            Some(900),
        )
        .await
        .unwrap_err();
        match err {
            AwsumeError::InvalidProfile { name, reason } => {
                assert_eq!(name, "base");
                assert!(reason.contains("--role-duration"));
            }
            other => panic!("expected InvalidProfile, got {other:?}"),
        }
    }
}
