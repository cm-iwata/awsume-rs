//! Proxy support for STS calls.
//!
//! `--proxy <URL>` (or `ALL_PROXY` / `HTTPS_PROXY` when the flag is absent)
//! selects how STS is reached:
//! - `socks://`, `socks5://`  : SOCKS5, destination resolved locally
//! - `socks5h://`             : SOCKS5, destination resolved by the proxy
//! - `http://`, `https://`    : HTTP CONNECT proxy (smithy's built-in support)

use std::sync::Arc;

use aws_smithy_http_client::Connector;
use aws_smithy_http_client::proxy::ProxyConfig;
use aws_smithy_http_client::tls;
use aws_smithy_runtime_api::client::http::{
    HttpClient, HttpConnector, HttpConnectorFuture, HttpConnectorSettings, SharedHttpClient,
    SharedHttpConnector,
};
use aws_smithy_runtime_api::client::orchestrator::{HttpRequest, HttpResponse};
use aws_smithy_runtime_api::client::result::ConnectorError;
use aws_smithy_runtime_api::client::runtime_components::RuntimeComponents;
use aws_smithy_types::body::SdkBody;
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector as HyperHttpConnector;
use hyper_util::client::legacy::connect::proxy::SocksV5;
use hyper_util::rt::TokioExecutor;

use crate::error::AwsumeError;

const ENV_VARS: &[&str] = &["ALL_PROXY", "all_proxy", "HTTPS_PROXY", "https_proxy"];
const DEFAULT_SOCKS_PORT: u16 = 1080;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxySetting {
    Socks {
        /// `http://host:port` of the SOCKS server (scheme only drives the TCP connector).
        uri: http::Uri,
        remote_dns: bool,
        auth: Option<(String, String)>,
    },
    Http {
        /// Proxy URL without userinfo.
        url: String,
        auth: Option<(String, String)>,
    },
}

/// Decide the proxy from the CLI flag, falling back to environment variables.
pub fn resolve(cli: Option<&str>) -> Result<Option<ProxySetting>, AwsumeError> {
    resolve_with(cli, |k| std::env::var(k).ok())
}

fn resolve_with(
    cli: Option<&str>,
    get_env: impl Fn(&str) -> Option<String>,
) -> Result<Option<ProxySetting>, AwsumeError> {
    if let Some(url) = cli {
        return parse(url).map(Some);
    }
    for key in ENV_VARS {
        if let Some(v) = get_env(key).filter(|v| !v.trim().is_empty()) {
            return parse(v.trim())
                .map(Some)
                .map_err(|e| AwsumeError::Proxy(format!("{key}: {e}")));
        }
    }
    Ok(None)
}

pub fn parse(url: &str) -> Result<ProxySetting, AwsumeError> {
    let err = |msg: &str| AwsumeError::Proxy(format!("{msg}: {url}"));

    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| err("proxy URL must include a scheme"))?;
    let scheme = scheme.to_ascii_lowercase();
    // authority = everything up to the first '/', '?' or '#'
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (auth, hostport) = match authority.rsplit_once('@') {
        Some((userinfo, hp)) => {
            let (u, p) = userinfo.split_once(':').unwrap_or((userinfo, ""));
            (Some((percent_decode(u), percent_decode(p))), hp)
        }
        None => (None, authority),
    };
    if hostport.is_empty() {
        return Err(err("proxy URL has no host"));
    }

    match scheme.as_str() {
        "socks" | "socks5" | "socks5h" => {
            let parsed: http::uri::Authority =
                hostport.parse().map_err(|_| err("invalid proxy host"))?;
            let port = parsed.port_u16().unwrap_or(DEFAULT_SOCKS_PORT);
            let uri = http::Uri::builder()
                .scheme("http")
                .authority(format!("{}:{}", parsed.host(), port))
                .path_and_query("/")
                .build()
                .map_err(|_| err("invalid proxy host"))?;
            Ok(ProxySetting::Socks {
                uri,
                remote_dns: scheme == "socks5h",
                auth,
            })
        }
        "http" | "https" => Ok(ProxySetting::Http {
            url: format!("{scheme}://{hostport}"),
            auth,
        }),
        _ => Err(err(
            "unsupported proxy scheme (use socks://, socks5://, socks5h://, http:// or https://)",
        )),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Build an SDK HTTP client that routes through the given proxy.
pub fn http_client(setting: &ProxySetting) -> Result<SharedHttpClient, AwsumeError> {
    match setting {
        ProxySetting::Http { url, auth } => {
            let mut config =
                ProxyConfig::all(url.as_str()).map_err(|e| AwsumeError::Proxy(e.to_string()))?;
            if let Some((u, p)) = auth {
                config = config.with_basic_auth(u.as_str(), p.as_str());
            }
            // Mirrors smithy's own `Builder::build_https`, adding the proxy config
            // (which is only exposed on `ConnectorBuilder`).
            Ok(
                aws_smithy_http_client::Builder::new().build_with_connector_fn(
                    move |settings, components| {
                        let mut builder = Connector::builder()
                            .proxy_config(config.clone())
                            .tls_provider(tls::Provider::Rustls(
                                tls::rustls_provider::CryptoMode::AwsLc,
                            ));
                        builder.set_connector_settings(settings.cloned());
                        if let Some(c) = components {
                            builder.set_sleep_impl(c.sleep_impl());
                        }
                        builder.build()
                    },
                ),
            )
        }
        ProxySetting::Socks {
            uri,
            remote_dns,
            auth,
        } => {
            let mut tcp = HyperHttpConnector::new();
            tcp.enforce_http(false);
            let mut socks = SocksV5::new(uri.clone(), tcp).local_dns(!remote_dns);
            if let Some((u, p)) = auth {
                socks = socks.with_auth(u.clone(), p.clone());
            }
            let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            let https = hyper_rustls::HttpsConnectorBuilder::new()
                .with_provider_and_native_roots(provider)
                .map_err(|e| AwsumeError::Proxy(format!("failed to set up TLS: {e}")))?
                .https_only()
                .enable_http1()
                .enable_http2()
                .wrap_connector(socks);
            let client = Client::builder(TokioExecutor::new()).build(https);
            Ok(SharedHttpClient::new(SocksHttpClient {
                connector: SharedHttpConnector::new(SocksConnector { client }),
            }))
        }
    }
}

type SocksHyperClient = Client<HttpsConnector<SocksV5<HyperHttpConnector>>, SdkBody>;

#[derive(Debug)]
struct SocksHttpClient {
    connector: SharedHttpConnector,
}

impl HttpClient for SocksHttpClient {
    fn http_connector(
        &self,
        _settings: &HttpConnectorSettings,
        _components: &RuntimeComponents,
    ) -> SharedHttpConnector {
        self.connector.clone()
    }
}

#[derive(Debug, Clone)]
struct SocksConnector {
    client: SocksHyperClient,
}

impl HttpConnector for SocksConnector {
    fn call(&self, request: HttpRequest) -> HttpConnectorFuture {
        let request = match request.try_into_http1x() {
            Ok(r) => r,
            Err(e) => return HttpConnectorFuture::ready(Err(ConnectorError::user(e.into()))),
        };
        let fut = self.client.request(request);
        HttpConnectorFuture::new(async move {
            let response = fut.await.map_err(|e| {
                if e.is_connect() {
                    ConnectorError::io(e.into())
                } else {
                    ConnectorError::other(e.into(), None)
                }
            })?;
            HttpResponse::try_from(response.map(SdkBody::from_body_1_x))
                .map_err(|e| ConnectorError::other(e.into(), None))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn socks_schemes() {
        for (url, remote) in [
            ("socks://127.0.0.1:1080", false),
            ("socks5://127.0.0.1:1080", false),
            ("socks5h://proxy.local:9050", true),
        ] {
            match parse(url).unwrap() {
                ProxySetting::Socks {
                    remote_dns, auth, ..
                } => {
                    assert_eq!(remote_dns, remote, "{url}");
                    assert_eq!(auth, None);
                }
                other => panic!("{url} -> {other:?}"),
            }
        }
    }

    #[test]
    fn socks_uri_and_default_port() {
        let ProxySetting::Socks { uri, .. } = parse("socks5h://proxy.local").unwrap() else {
            panic!()
        };
        assert_eq!(uri.host(), Some("proxy.local"));
        assert_eq!(uri.port_u16(), Some(1080));
    }

    #[test]
    fn socks_auth_is_extracted() {
        let ProxySetting::Socks { uri, auth, .. } =
            parse("socks5://us%40er:p%3Ass@10.0.0.1:1081").unwrap()
        else {
            panic!()
        };
        assert_eq!(auth, Some(("us@er".into(), "p:ss".into())));
        assert_eq!(uri.authority().unwrap().as_str(), "10.0.0.1:1081");
    }

    #[test]
    fn http_schemes() {
        assert_eq!(
            parse("http://proxy:3128").unwrap(),
            ProxySetting::Http {
                url: "http://proxy:3128".into(),
                auth: None
            }
        );
        assert_eq!(
            parse("HTTPS://u:p@proxy:443/").unwrap(),
            ProxySetting::Http {
                url: "https://proxy:443".into(),
                auth: Some(("u".into(), "p".into()))
            }
        );
    }

    #[test]
    fn invalid_urls() {
        assert!(parse("ftp://proxy:21").is_err());
        assert!(parse("socks4://proxy:1080").is_err());
        assert!(parse("proxy:1080").is_err());
        assert!(parse("socks5://").is_err());
    }

    #[test]
    fn resolve_prefers_cli_over_env() {
        let env = |k: &str| (k == "ALL_PROXY").then(|| "http://env:3128".to_string());
        let got = resolve_with(Some("socks5h://cli:1080"), env).unwrap();
        assert!(matches!(got, Some(ProxySetting::Socks { .. })));
    }

    #[test]
    fn resolve_falls_back_to_env() {
        let env = |k: &str| (k == "https_proxy").then(|| "socks5h://env:1080".to_string());
        let got = resolve_with(None, env).unwrap();
        assert!(matches!(
            got,
            Some(ProxySetting::Socks {
                remote_dns: true,
                ..
            })
        ));
        assert_eq!(resolve_with(None, no_env).unwrap(), None);
    }

    #[test]
    fn http_client_builds_for_each_kind() {
        let _ = http_client(&parse("socks5h://127.0.0.1:1080").unwrap()).unwrap();
        let _ = http_client(&parse("http://127.0.0.1:3128").unwrap()).unwrap();
    }
}
