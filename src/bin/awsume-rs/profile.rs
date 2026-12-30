use std::collections::HashSet;

use crate::config::{ProfileMap, RawProfile};
use crate::error::AwsumeError;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ProfileKind {
    Static,
    StaticWithMfa,
    AssumeRole,
    CredentialProcess,
}

pub fn classify(profile: &RawProfile) -> ProfileKind {
    if profile.contains_key("role_arn") {
        ProfileKind::AssumeRole
    } else if profile.contains_key("credential_process") {
        ProfileKind::CredentialProcess
    } else if profile.contains_key("mfa_serial") {
        ProfileKind::StaticWithMfa
    } else {
        ProfileKind::Static
    }
}

pub fn get_role_chain(profiles: &ProfileMap, target: &str) -> Result<Vec<String>, AwsumeError> {
    let mut chain: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut current = target.to_string();

    loop {
        if !profiles.contains_key(&current) {
            if chain.is_empty() {
                return Err(AwsumeError::ProfileNotFound(current));
            }
            return Err(AwsumeError::InvalidProfile {
                name: chain.last().cloned().unwrap_or_default(),
                reason: format!("source_profile '{}' not found", current),
            });
        }
        if !seen.insert(current.clone()) {
            return Err(AwsumeError::CircularRoleChain(current));
        }
        chain.push(current.clone());
        let profile = &profiles[&current];
        let Some(source) = profile.get("source_profile") else {
            break;
        };
        current = source.to_string();
    }

    chain.reverse();
    Ok(chain)
}

pub fn get_region(profiles: &ProfileMap, target: &str) -> Option<String> {
    if let Some(p) = profiles.get(target) {
        if let Some(r) = p.get("region") {
            return Some(r.to_string());
        }
        if let Some(source) = p.get("source_profile") {
            if let Some(sp) = profiles.get(source) {
                if let Some(r) = sp.get("region") {
                    return Some(r.to_string());
                }
            }
        }
    }
    if let Some(default) = profiles.get("default") {
        if let Some(r) = default.get("region") {
            return Some(r.to_string());
        }
    }
    None
}

pub fn get_session_name(profile: &RawProfile, target_name: &str) -> String {
    profile
        .get("role_session_name")
        .map(str::to_string)
        .unwrap_or_else(|| target_name.to_string())
}

pub fn get_external_id(profile: &RawProfile) -> Option<String> {
    profile.get("external_id").map(str::to_string)
}

pub fn get_duration_seconds(profile: &RawProfile) -> Option<i32> {
    profile.get("duration_seconds").and_then(|s| s.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;

    fn make_profile(pairs: &[(&str, &str)]) -> RawProfile {
        let mut m = IndexMap::new();
        for (k, v) in pairs {
            m.insert((*k).to_string(), (*v).to_string());
        }
        RawProfile(m)
    }

    #[test]
    fn classify_static() {
        let p = make_profile(&[("aws_access_key_id", "AK"), ("aws_secret_access_key", "SK")]);
        assert_eq!(classify(&p), ProfileKind::Static);
    }

    #[test]
    fn classify_static_with_mfa() {
        let p = make_profile(&[
            ("aws_access_key_id", "AK"),
            ("aws_secret_access_key", "SK"),
            ("mfa_serial", "arn:aws:iam::123:mfa/foo"),
        ]);
        assert_eq!(classify(&p), ProfileKind::StaticWithMfa);
    }

    #[test]
    fn classify_assume_role() {
        let p = make_profile(&[("role_arn", "arn:..."), ("source_profile", "default")]);
        assert_eq!(classify(&p), ProfileKind::AssumeRole);
    }

    #[test]
    fn classify_credential_process() {
        let p = make_profile(&[("credential_process", "op signin ...")]);
        assert_eq!(classify(&p), ProfileKind::CredentialProcess);
    }

    #[test]
    fn single_profile_chain() {
        let mut profiles: ProfileMap = IndexMap::new();
        profiles.insert(
            "default".to_string(),
            make_profile(&[("aws_access_key_id", "AK"), ("aws_secret_access_key", "SK")]),
        );
        let chain = get_role_chain(&profiles, "default").unwrap();
        assert_eq!(chain, vec!["default".to_string()]);
    }

    #[test]
    fn multi_step_chain() {
        let mut profiles: ProfileMap = IndexMap::new();
        profiles.insert(
            "base".to_string(),
            make_profile(&[("aws_access_key_id", "AK"), ("aws_secret_access_key", "SK")]),
        );
        profiles.insert(
            "mid".to_string(),
            make_profile(&[("role_arn", "arn:mid"), ("source_profile", "base")]),
        );
        profiles.insert(
            "top".to_string(),
            make_profile(&[("role_arn", "arn:top"), ("source_profile", "mid")]),
        );
        let chain = get_role_chain(&profiles, "top").unwrap();
        assert_eq!(
            chain,
            vec!["base".to_string(), "mid".to_string(), "top".to_string()]
        );
    }

    #[test]
    fn circular_chain_detected() {
        let mut profiles: ProfileMap = IndexMap::new();
        profiles.insert(
            "a".to_string(),
            make_profile(&[("role_arn", "arn:a"), ("source_profile", "b")]),
        );
        profiles.insert(
            "b".to_string(),
            make_profile(&[("role_arn", "arn:b"), ("source_profile", "a")]),
        );
        let err = get_role_chain(&profiles, "a").unwrap_err();
        match err {
            AwsumeError::CircularRoleChain(_) => {}
            other => panic!("expected CircularRoleChain, got {other:?}"),
        }
    }

    #[test]
    fn missing_source_profile() {
        let mut profiles: ProfileMap = IndexMap::new();
        profiles.insert(
            "a".to_string(),
            make_profile(&[("role_arn", "arn:a"), ("source_profile", "nope")]),
        );
        let err = get_role_chain(&profiles, "a").unwrap_err();
        match err {
            AwsumeError::InvalidProfile { .. } => {}
            other => panic!("expected InvalidProfile, got {other:?}"),
        }
    }

    #[test]
    fn missing_target_profile() {
        let profiles: ProfileMap = IndexMap::new();
        let err = get_role_chain(&profiles, "ghost").unwrap_err();
        match err {
            AwsumeError::ProfileNotFound(name) => assert_eq!(name, "ghost"),
            other => panic!("expected ProfileNotFound, got {other:?}"),
        }
    }
}
