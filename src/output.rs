use crate::resolve::ResolvedCredentials;

const NONE_LITERAL: &str = "None";

pub fn print_awsume(creds: &ResolvedCredentials) {
    println!("{}", format_awsume_line(creds));
}

pub fn print_unset() {
    println!("Unset []");
}

pub fn format_awsume_line(creds: &ResolvedCredentials) -> String {
    let expiration = creds
        .expiration
        .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    format!(
        "Awsume {} {} {} {} {} {} {}",
        escape(&creds.access_key_id),
        escape(&creds.secret_access_key),
        opt(&creds.session_token),
        opt(&creds.region),
        escape(&creds.target_profile),
        opt(&creds.aws_profile),
        opt(&expiration),
    )
}

fn opt(value: &Option<String>) -> String {
    match value {
        Some(v) => escape(v),
        None => NONE_LITERAL.to_string(),
    }
}

fn escape(value: &str) -> String {
    if value.chars().any(char::is_whitespace) {
        panic!("awsume output field contains whitespace: {:?}", value);
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample(session: Option<&str>, region: Option<&str>, expiration: bool) -> ResolvedCredentials {
        ResolvedCredentials {
            access_key_id: "AKIA".to_string(),
            secret_access_key: "SK".to_string(),
            session_token: session.map(str::to_string),
            region: region.map(str::to_string),
            target_profile: "foo".to_string(),
            aws_profile: None,
            expiration: if expiration {
                Some(chrono::Utc.with_ymd_and_hms(2030, 1, 2, 3, 4, 5).unwrap())
            } else {
                None
            },
        }
    }

    #[test]
    fn formats_full_line() {
        let creds = sample(Some("ST"), Some("ap-northeast-1"), true);
        let line = format_awsume_line(&creds);
        assert_eq!(
            line,
            "Awsume AKIA SK ST ap-northeast-1 foo None 2030-01-02T03:04:05Z"
        );
    }

    #[test]
    fn formats_with_none_fields() {
        let creds = sample(None, None, false);
        let line = format_awsume_line(&creds);
        assert_eq!(line, "Awsume AKIA SK None None foo None None");
    }

    #[test]
    #[should_panic(expected = "whitespace")]
    fn rejects_whitespace_in_field() {
        let mut creds = sample(None, None, false);
        creds.access_key_id = "AK IA".to_string();
        format_awsume_line(&creds);
    }
}
