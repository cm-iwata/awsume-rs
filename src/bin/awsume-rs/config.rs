use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use ini::{Ini, ParseOption};

use crate::error::AwsumeError;

const AWS_CONFIG_PARSE_OPTION: ParseOption = ParseOption {
    enabled_quote: false,
    enabled_escape: false,
    enabled_indented_mutiline_value: false,
    enabled_preserve_key_leading_whitespace: false,
};

pub type ProfileMap = IndexMap<String, RawProfile>;

#[derive(Debug, Default, Clone)]
pub struct RawProfile(pub IndexMap<String, String>);

impl RawProfile {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }
}

pub fn credentials_path() -> PathBuf {
    if let Ok(p) = std::env::var("AWS_SHARED_CREDENTIALS_FILE") {
        return PathBuf::from(p);
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".aws").join("credentials")
}

pub fn config_path() -> PathBuf {
    if let Ok(p) = std::env::var("AWS_CONFIG_FILE") {
        return PathBuf::from(p);
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".aws").join("config")
}

pub fn load_all() -> Result<ProfileMap, AwsumeError> {
    let creds_path = credentials_path();
    let cfg_path = config_path();

    let creds = load_ini(&creds_path, false)?;
    let cfg = load_ini(&cfg_path, true)?;
    Ok(merge(creds, cfg))
}

fn load_ini(path: &Path, strip_profile_prefix: bool) -> Result<ProfileMap, AwsumeError> {
    if !path.exists() {
        return Ok(IndexMap::new());
    }
    let raw = std::fs::read_to_string(path)?;
    parse_ini_str(&raw, strip_profile_prefix)
}

pub fn parse_ini_str(input: &str, strip_profile_prefix: bool) -> Result<ProfileMap, AwsumeError> {
    let ini = Ini::load_from_str_opt(input, AWS_CONFIG_PARSE_OPTION)?;
    let mut profiles: ProfileMap = IndexMap::new();
    for (section, props) in ini.iter() {
        let Some(raw_name) = section else { continue };
        let name = if strip_profile_prefix {
            normalize_config_section(raw_name)
        } else {
            raw_name.to_string()
        };
        let entry = profiles.entry(name).or_default();
        for (k, v) in props.iter() {
            entry.0.insert(k.to_string(), v.to_string());
        }
    }
    Ok(profiles)
}

fn normalize_config_section(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("profile ") {
        rest.trim().to_string()
    } else {
        raw.to_string()
    }
}

fn merge(creds: ProfileMap, cfg: ProfileMap) -> ProfileMap {
    let mut out: ProfileMap = IndexMap::new();
    for (name, profile) in cfg {
        out.entry(name).or_default().0.extend(profile.0);
    }
    for (name, profile) in creds {
        let entry = out.entry(name).or_default();
        for (k, v) in profile.0 {
            entry.0.insert(k, v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_profile_prefix() {
        let input = "[profile foo]\nregion = us-west-2\n[bar]\nregion = us-east-1\n";
        let m = parse_ini_str(input, true).unwrap();
        assert!(m.contains_key("foo"));
        assert!(m.contains_key("bar"));
        assert_eq!(m["foo"].get("region"), Some("us-west-2"));
    }

    #[test]
    fn keeps_section_name_for_credentials() {
        let input = "[default]\naws_access_key_id = AKIA\naws_secret_access_key = SECRET\n";
        let m = parse_ini_str(input, false).unwrap();
        assert_eq!(m["default"].get("aws_access_key_id"), Some("AKIA"));
    }

    #[test]
    fn credentials_override_config_on_merge() {
        let cfg = parse_ini_str(
            "[profile foo]\nregion = us-west-2\naws_access_key_id = OLD\n",
            true,
        )
        .unwrap();
        let creds = parse_ini_str("[foo]\naws_access_key_id = NEW\n", false).unwrap();
        let merged = merge(creds, cfg);
        assert_eq!(merged["foo"].get("aws_access_key_id"), Some("NEW"));
        assert_eq!(merged["foo"].get("region"), Some("us-west-2"));
    }

    #[test]
    fn handles_windows_line_endings() {
        let input = "[default]\r\naws_access_key_id = AKIA\r\naws_secret_access_key = SK\r\n";
        let m = parse_ini_str(input, false).unwrap();
        assert_eq!(m["default"].get("aws_access_key_id"), Some("AKIA"));
        assert_eq!(m["default"].get("aws_secret_access_key"), Some("SK"));
    }
}
