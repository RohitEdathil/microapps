//! Outbound network requests restricted to user-approved domains.

use std::{collections::BTreeMap, io, time::Duration};

use reqwest::{
    Method, Url,
    header::{HeaderMap, HeaderName, HeaderValue},
    redirect::Policy,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use url::Host;

use crate::{core::context::Context, services::settings};

/// Network-related app settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct NetworkSettings {
    /// Hosts the app and agent may request, for example `api.example.com` or
    /// `*.example.com`.
    #[serde(default)]
    pub allowed_domains: Vec<String>,
}

impl NetworkSettings {
    /// Rejects allowed-domain patterns the matcher cannot interpret.
    pub fn validate(&self) -> io::Result<()> {
        for pattern in &self.allowed_domains {
            if parse_pattern(pattern).is_none() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "`{pattern}` is not a valid allowed domain; use an exact host \
                         or a leading `*.` subdomain pattern"
                    ),
                ));
            }
        }

        Ok(())
    }
}

/// Result of an outbound network request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct NetworkResponse {
    /// URL after any followed redirects.
    pub url: String,
    /// Response status code.
    pub status: u16,
    /// Whether the status is in the 2xx range.
    pub ok: bool,
    /// Response headers, with repeated names joined by commas.
    pub headers: BTreeMap<String, String>,
    /// Response body decoded as UTF-8; invalid bytes are replaced.
    pub body: String,
    /// Whether the body exceeded the size limit and was cut short.
    pub body_truncated: bool,
}

/// Maximum response body returned to a caller.
const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

/// Timeout applied to the whole request, including redirects and the body.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Redirects followed before the request fails.
const MAX_REDIRECTS: usize = 10;

/// Sends one network request if its host is allowed by the app's settings.
pub async fn request(
    ctx: &Context,
    app_id: &str,
    method: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
) -> io::Result<NetworkResponse> {
    let settings = settings::get(ctx, app_id).await?;
    let allowed_domains = settings.network.allowed_domains;
    let url = parse_url(url)?;
    let host = url
        .host_str()
        .ok_or_else(|| invalid_input("the request URL has no host"))?;

    ensure_allowed(host, &allowed_domains)?;

    let method = parse_method(method)?;
    let headers = parse_headers(headers)?;
    let client = build_client(allowed_domains);

    let mut builder = client.request(method, url).headers(headers);

    if let Some(body) = body {
        builder = builder.body(body.to_owned());
    }

    let response = builder
        .send()
        .await
        .map_err(|error| io::Error::other(format!("network request failed: {error}")))?;
    let status = response.status();
    let final_url = response.url().to_string();
    let headers = response_headers(response.headers());

    if let Some(length) = response.content_length()
        && length > MAX_RESPONSE_BYTES as u64
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("response body is larger than the {MAX_RESPONSE_BYTES} byte limit"),
        ));
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|error| io::Error::other(format!("failed to read the response body: {error}")))?;
    let body_truncated = bytes.len() > MAX_RESPONSE_BYTES;
    let body = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_RESPONSE_BYTES)]).into_owned();

    Ok(NetworkResponse {
        url: final_url,
        status: status.as_u16(),
        ok: status.is_success(),
        headers,
        body,
        body_truncated,
    })
}

/// Checks which hosts match an app's allowed domain patterns.
pub async fn domains_allowed(
    ctx: &Context,
    app_id: &str,
    domains: &[String],
) -> io::Result<Vec<bool>> {
    let settings = settings::get(ctx, app_id).await?;

    Ok(domains
        .iter()
        .map(|domain| is_allowed(domain, &settings.network.allowed_domains))
        .collect())
}

/// Rejects a host unless it matches one of the allowed domain patterns.
pub fn ensure_allowed(host: &str, allowed_domains: &[String]) -> io::Result<()> {
    if is_allowed(host, allowed_domains) {
        return Ok(());
    }

    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "host `{host}` is not allowed. Ask the user to add it in the app's network \
             settings; see the `app-network` skill for details."
        ),
    ))
}

/// Returns whether a host matches any allowed pattern.
fn is_allowed(host: &str, allowed_domains: &[String]) -> bool {
    let Some(host) = canonical_host(host) else {
        return false;
    };

    allowed_domains
        .iter()
        // Settings writes validate patterns; ignore any invalid entries left by
        // manual edits, but never match them.
        .filter_map(|pattern| parse_pattern(pattern))
        .any(|pattern| match pattern {
            DomainPattern::Exact(domain) => host == domain,
            DomainPattern::Subdomains(base) => {
                host.len() > base.len()
                    && host.ends_with(&base)
                    && host.as_bytes()[host.len() - base.len() - 1] == b'.'
            }
        })
}

fn build_client(allowed_domains: Vec<String>) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(Policy::custom(move |attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.error("too many redirects");
            }

            let allowed = attempt
                .url()
                .host_str()
                .is_some_and(|host| ensure_allowed(host, &allowed_domains).is_ok());

            if allowed {
                attempt.follow()
            } else {
                attempt.error("redirect target is not an allowed domain")
            }
        }))
        .build()
        .expect("network client configuration is valid")
}

fn parse_url(value: &str) -> io::Result<Url> {
    let url =
        Url::parse(value.trim()).map_err(|error| invalid_input(format!("invalid URL: {error}")))?;

    if !matches!(url.scheme(), "http" | "https") {
        return Err(invalid_input("only http and https URLs are allowed"));
    }

    if url.host_str().is_none() {
        return Err(invalid_input("the request URL has no host"));
    }

    Ok(url)
}

fn parse_method(value: &str) -> io::Result<Method> {
    let value = value.trim();

    if value.is_empty() {
        return Ok(Method::GET);
    }

    Method::from_bytes(value.to_ascii_uppercase().as_bytes())
        .map_err(|error| invalid_input(format!("invalid request method: {error}")))
}

fn parse_headers(headers: &BTreeMap<String, String>) -> io::Result<HeaderMap> {
    let mut result = HeaderMap::with_capacity(headers.len());

    for (name, value) in headers {
        let name = HeaderName::from_bytes(name.trim().as_bytes())
            .map_err(|error| invalid_input(format!("invalid header name `{name}`: {error}")))?;
        let value = HeaderValue::from_str(value).map_err(|error| {
            invalid_input(format!("invalid value for header `{name}`: {error}"))
        })?;

        result.append(name, value);
    }

    Ok(result)
}

fn response_headers(headers: &HeaderMap) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();

    for (name, value) in headers {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();

        result
            .entry(name.as_str().to_owned())
            .and_modify(|existing: &mut String| {
                existing.push_str(", ");
                existing.push_str(&value);
            })
            .or_insert(value);
    }

    result
}

/// A parsed allowed-domain pattern.
enum DomainPattern {
    /// Matches one exact host.
    Exact(String),
    /// Matches subdomains of a host at any depth, but not the host itself.
    Subdomains(String),
}

/// Parses a configured domain, accepting only a bare host or `*.` pattern.
fn parse_pattern(value: &str) -> Option<DomainPattern> {
    let value = value.trim();

    if let Some(base) = value.strip_prefix("*.") {
        canonical_host(base).map(DomainPattern::Subdomains)
    } else if value.contains('*') {
        // Only a leading `*.` is a supported wildcard.
        None
    } else {
        canonical_host(value).map(DomainPattern::Exact)
    }
}

/// Extracts a canonical bare host, rejecting schemes, paths and ports.
fn canonical_host(value: &str) -> Option<String> {
    let value = value.trim();

    if value.contains('*') {
        return None;
    }

    Host::parse(value)
        .ok()
        .map(|host| host.to_string().trim_end_matches('.').to_owned())
        .filter(|host| !host.is_empty())
}

fn invalid_input(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_and_subdomain_patterns() {
        let allowed = vec![
            "api.example.com".to_owned(),
            "*.example.org".to_owned(),
            "docs.example.net".to_owned(),
        ];

        assert!(ensure_allowed("api.example.com", &allowed).is_ok());
        assert!(ensure_allowed("API.EXAMPLE.COM.", &allowed).is_ok());
        assert!(ensure_allowed("a.example.org", &allowed).is_ok());
        assert!(ensure_allowed("a.b.example.org", &allowed).is_ok());
        assert!(ensure_allowed("docs.example.net", &allowed).is_ok());
        assert!(ensure_allowed("example.org", &allowed).is_err());
        assert!(ensure_allowed("example.com", &allowed).is_err());
        assert!(ensure_allowed("evil.com", &allowed).is_err());
    }

    #[test]
    fn only_a_leading_wildcard_is_supported() {
        assert!(ensure_allowed("evilexample.com", &["*example.com".to_owned()]).is_err());
        assert!(ensure_allowed("api.example.com", &["api.*.example.com".to_owned()]).is_err());
        assert!(ensure_allowed("anything.com", &["*".to_owned()]).is_err());
        assert!(ensure_allowed("example.com", &["*.".to_owned()]).is_err());
    }

    #[test]
    fn validates_patterns_before_they_are_saved() {
        let valid = NetworkSettings {
            allowed_domains: vec![
                "api.example.com".to_owned(),
                "*.example.org".to_owned(),
                "docs.example.net".to_owned(),
            ],
        };
        assert!(valid.validate().is_ok());

        for invalid in [
            "*example.com",
            "api.*.example.com",
            "*",
            "*.",
            "https://api.example.com",
            "api.example.com/path",
            "api.example.com:8443",
        ] {
            let settings = NetworkSettings {
                allowed_domains: vec![invalid.to_owned()],
            };
            let error = settings
                .validate()
                .expect_err("invalid patterns must be rejected");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn canonicalizes_hosts_and_patterns() {
        assert!(ensure_allowed("münich.com", &["münich.com".to_owned()]).is_ok());
        assert!(ensure_allowed("API.Example.COM", &["api.example.com".to_owned()]).is_ok());
        assert!(ensure_allowed("API.Example.COM.", &["api.example.com".to_owned()]).is_ok());
    }

    #[test]
    fn checks_saved_domains_for_an_app() {
        use std::fs as std_fs;

        use uuid::Uuid;

        use crate::services::{
            apps::{APP_ID_PREFIX, SOURCE_DIRECTORY},
            settings::{self, AppSettings},
        };

        let data_dir = std::env::temp_dir().join(format!(
            "microapps-network-test-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ));
        let app_id = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        let source_dir = data_dir.join("apps").join(&app_id).join(SOURCE_DIRECTORY);
        std_fs::create_dir_all(&source_dir).expect("create source dir");
        std_fs::write(source_dir.join("index.html"), "<h1>app</h1>").expect("write index");

        let ctx = Context::for_test(&data_dir);
        tauri::async_runtime::block_on(settings::put(
            &ctx,
            &app_id,
            AppSettings {
                network: NetworkSettings {
                    allowed_domains: vec!["*.example.com".to_owned()],
                },
                ..AppSettings::default()
            },
        ))
        .expect("put settings");

        let checked = tauri::async_runtime::block_on(domains_allowed(
            &ctx,
            &app_id,
            &[
                "api.example.com".to_owned(),
                "example.com".to_owned(),
                "evil.com".to_owned(),
            ],
        ))
        .expect("check domains");

        assert_eq!(checked, [true, false, false]);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn an_empty_allowlist_blocks_every_host() {
        let error = ensure_allowed("example.com", &[]).expect_err("blocked");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn rejects_non_http_urls() {
        assert_eq!(
            parse_url("file:///etc/passwd").expect_err("blocked").kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            parse_url("not a url").expect_err("invalid").kind(),
            io::ErrorKind::InvalidInput
        );
        assert!(parse_url("https://example.com/path").is_ok());
    }

    #[test]
    fn defaults_an_empty_method_to_get() {
        assert_eq!(parse_method("").expect("method"), Method::GET);
        assert_eq!(parse_method("post").expect("method"), Method::POST);
        assert!(parse_method("not a method").is_err());
    }
}
