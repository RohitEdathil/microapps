//! Outbound network requests restricted to user-approved domains.

use std::{
    collections::{BTreeMap, HashSet},
    io,
    time::Duration,
};

use reqwest::{
    Method, Url,
    header::{HeaderMap, HeaderName, HeaderValue},
    redirect::Policy,
};
use rmcp::schemars;
use serde::{Deserialize, Serialize};
use url::Host;

use crate::{core::context::Context, services::settings};

/// A user-configured secret, used through `{{secret:name}}` header placeholders.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct NetworkSecret {
    /// Name referenced by `{{secret:name}}` placeholders.
    pub name: String,
    /// Value substituted into request headers. Never returned to agents.
    pub value: String,
}

/// An allowed host and the secrets that may be sent to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct NetworkDomain {
    /// Host the app and agent may request, for example `api.example.com` or
    /// `*.example.com`.
    pub domain: String,
    /// Secrets the app may substitute into request headers for this host.
    #[serde(default)]
    pub secrets: Vec<NetworkSecret>,
}

/// Network-related app settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct NetworkSettings {
    /// Hosts the app may request, each with the secrets allowed for it.
    #[serde(default)]
    pub domains: Vec<NetworkDomain>,
}

impl NetworkSettings {
    /// Rejects settings the request path cannot interpret safely.
    pub fn validate(&self) -> io::Result<()> {
        let mut patterns = HashSet::new();
        let mut names = HashSet::new();

        for domain in &self.domains {
            let pattern = parse_pattern(&domain.domain).ok_or_else(|| {
                invalid_input(format!(
                    "`{}` is not a valid allowed domain; use an exact host or a \
                     leading `*.` subdomain pattern",
                    domain.domain
                ))
            })?;

            if !patterns.insert(pattern) {
                return Err(invalid_input(format!(
                    "domain `{}` is configured more than once",
                    domain.domain
                )));
            }

            for secret in &domain.secrets {
                if !is_valid_secret_name(&secret.name) {
                    return Err(invalid_input(format!(
                        "`{}` is not a valid secret name; use letters, digits, `-` or \
                         `_`",
                        secret.name
                    )));
                }

                if !names.insert(secret.name.as_str()) {
                    return Err(invalid_input(format!(
                        "secret `{}` is configured more than once",
                        secret.name
                    )));
                }

                if secret.value.is_empty() {
                    return Err(invalid_input(format!(
                        "secret `{}` must have a value",
                        secret.name
                    )));
                }

                HeaderValue::from_str(&secret.value).map_err(|_| {
                    invalid_input(format!(
                        "secret `{}` contains characters a request header cannot hold",
                        secret.name
                    ))
                })?;
            }
        }

        Ok(())
    }

    /// Returns the configured domain that matches a host.
    fn find_matching_domain(&self, host: &str) -> Option<&NetworkDomain> {
        find_matching_domain(&self.domains, host)
    }
}

/// One domain and the secrets to check for it.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
pub struct NetworkDependency {
    /// Host to check against the app's allowed domains.
    pub domain: String,
    /// Secret names to check against this domain.
    #[serde(default)]
    pub secrets: Vec<String>,
}

/// Which requested dependencies are configured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct NetworkDependencyResult {
    /// Whether the domain is allowed.
    pub domain: bool,
    /// One result per requested secret name, in order.
    pub secrets: Vec<bool>,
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

/// Delimiters around a secret placeholder in a header value.
const SECRET_PLACEHOLDER_PREFIX: &str = "{{secret:";
const SECRET_PLACEHOLDER_SUFFIX: &str = "}}";

/// Sends one network request if its host is allowed by the app's settings.
pub async fn request(
    ctx: &Context,
    app_id: &str,
    method: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: Option<&str>,
) -> io::Result<NetworkResponse> {
    let settings = settings::get(ctx, app_id, true).await?;
    let domains = settings.network.domains;
    let url = parse_url(url)?;
    let host = url
        .host_str()
        .ok_or_else(|| invalid_input("the request URL has no host"))?
        .to_owned();
    let domain = find_matching_domain(&domains, &host).ok_or_else(|| not_allowed(&host))?;

    let method = parse_method(method)?;
    let (headers, uses_secrets) = parse_headers(headers, domain)?;
    let client = build_client(domains, uses_secrets.then_some(host));

    let mut builder = client.request(method, url).headers(headers);

    if let Some(body) = body {
        builder = builder.body(body.to_owned());
    }

    let mut response = builder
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

    let (bytes, body_truncated) = read_body(&mut response).await?;
    let body = String::from_utf8_lossy(&bytes).into_owned();

    Ok(NetworkResponse {
        url: final_url,
        status: status.as_u16(),
        ok: status.is_success(),
        headers,
        body,
        body_truncated,
    })
}

/// Reads at most `MAX_RESPONSE_BYTES` and reports whether more was available.
async fn read_body(response: &mut reqwest::Response) -> io::Result<(Vec<u8>, bool)> {
    let mut body = Vec::new();

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| io::Error::other(format!("failed to read the response body: {error}")))?
    {
        let remaining = MAX_RESPONSE_BYTES - body.len();

        if chunk.len() > remaining {
            body.extend_from_slice(&chunk[..remaining]);
            return Ok((body, true));
        }

        body.extend_from_slice(&chunk);
    }

    Ok((body, false))
}

/// Checks which requested domains and secrets are configured for an app.
pub async fn check_dependencies(
    ctx: &Context,
    app_id: &str,
    dependencies: &[NetworkDependency],
) -> io::Result<Vec<NetworkDependencyResult>> {
    let settings = settings::get(ctx, app_id, false).await?;
    let network = settings.network;

    Ok(dependencies
        .iter()
        .map(|dependency| {
            let domain = network.find_matching_domain(&dependency.domain);
            let secrets = dependency
                .secrets
                .iter()
                .map(|name| {
                    domain.is_some_and(|domain| {
                        domain.secrets.iter().any(|secret| secret.name == *name)
                    })
                })
                .collect();

            NetworkDependencyResult {
                domain: domain.is_some(),
                secrets,
            }
        })
        .collect())
}

/// Returns the configured domain that matches a host.
fn find_matching_domain<'a>(domains: &'a [NetworkDomain], host: &str) -> Option<&'a NetworkDomain> {
    let host = canonical_host(host)?;

    domains
        .iter()
        .find(|domain| pattern_matches(&host, &domain.domain))
}

/// Returns whether a canonical host matches an allowed pattern.
fn pattern_matches(host: &str, pattern: &str) -> bool {
    // Settings writes validate patterns; ignore any invalid entries left by
    // manual edits, but never match them.
    match parse_pattern(pattern) {
        Some(DomainPattern::Exact(domain)) => host == domain,
        Some(DomainPattern::Subdomains(base)) => {
            host.len() > base.len()
                && host.ends_with(&base)
                && host.as_bytes()[host.len() - base.len() - 1] == b'.'
        }
        None => false,
    }
}

fn not_allowed(host: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("host `{host}` is not allowed. See the `app-network` skill for details."),
    )
}

fn build_client(domains: Vec<NetworkDomain>, secret_host: Option<String>) -> reqwest::Client {
    let secret_host = secret_host.and_then(|host| canonical_host(&host));

    reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(Policy::custom(move |attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.error("too many redirects");
            }

            let host = attempt.url().host_str();
            let allowed = host
                .and_then(|host| find_matching_domain(&domains, host))
                .is_some();

            if !allowed {
                return attempt.error("redirect target is not an allowed domain");
            }

            if let Some(secret_host) = &secret_host {
                let same_host = host
                    .and_then(canonical_host)
                    .is_some_and(|host| &host == secret_host);

                if !same_host {
                    return attempt.error(
                        "redirects to another host are not followed when the request uses \
                         secrets",
                    );
                }
            }

            attempt.follow()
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

fn parse_headers(
    headers: &BTreeMap<String, String>,
    domain: &NetworkDomain,
) -> io::Result<(HeaderMap, bool)> {
    let mut result = HeaderMap::with_capacity(headers.len());
    let mut uses_secrets = false;

    for (name, value) in headers {
        let name = HeaderName::from_bytes(name.trim().as_bytes())
            .map_err(|error| invalid_input(format!("invalid header name `{name}`: {error}")))?;
        let (value, resolved) = resolve_secrets(value, domain)?;
        let value = HeaderValue::from_str(&value).map_err(|error| {
            invalid_input(format!("invalid value for header `{name}`: {error}"))
        })?;

        uses_secrets |= resolved;
        result.append(name, value);
    }

    Ok((result, uses_secrets))
}

/// Replaces `{{secret:name}}` placeholders in one header value.
fn resolve_secrets(value: &str, domain: &NetworkDomain) -> io::Result<(String, bool)> {
    let mut resolved = String::with_capacity(value.len());
    let mut remaining = value;
    let mut used = false;

    while let Some(start) = remaining.find(SECRET_PLACEHOLDER_PREFIX) {
        resolved.push_str(&remaining[..start]);

        let after_prefix = &remaining[start + SECRET_PLACEHOLDER_PREFIX.len()..];
        let end = after_prefix
            .find(SECRET_PLACEHOLDER_SUFFIX)
            .ok_or_else(|| invalid_input("a `{{secret:` placeholder is missing its `}}`"))?;
        let name = after_prefix[..end].trim();

        let secret = domain
            .secrets
            .iter()
            .find(|secret| secret.name == name)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "secret `{name}` is not configured for domain `{}`.",
                        domain.domain
                    ),
                )
            })?;

        resolved.push_str(&secret.value);
        used = true;
        remaining = &after_prefix[end + SECRET_PLACEHOLDER_SUFFIX.len()..];
    }

    resolved.push_str(remaining);

    Ok((resolved, used))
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
#[derive(PartialEq, Eq, Hash)]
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

/// Returns whether a name can be referenced from a secret placeholder.
fn is_valid_secret_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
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

    fn domains(patterns: &[&str]) -> Vec<NetworkDomain> {
        patterns
            .iter()
            .map(|pattern| NetworkDomain {
                domain: (*pattern).to_owned(),
                secrets: vec![],
            })
            .collect()
    }

    #[test]
    fn matches_exact_and_subdomain_patterns() {
        let allowed = domains(&["api.example.com", "*.example.org", "docs.example.net"]);

        assert!(find_matching_domain(&allowed, "api.example.com").is_some());
        assert!(find_matching_domain(&allowed, "API.EXAMPLE.COM.").is_some());
        assert!(find_matching_domain(&allowed, "a.example.org").is_some());
        assert!(find_matching_domain(&allowed, "a.b.example.org").is_some());
        assert!(find_matching_domain(&allowed, "docs.example.net").is_some());
        assert!(find_matching_domain(&allowed, "example.org").is_none());
        assert!(find_matching_domain(&allowed, "example.com").is_none());
        assert!(find_matching_domain(&allowed, "evil.com").is_none());
    }

    #[test]
    fn only_a_leading_wildcard_is_supported() {
        assert!(find_matching_domain(&domains(&["*example.com"]), "evilexample.com").is_none());
        assert!(
            find_matching_domain(&domains(&["api.*.example.com"]), "api.example.com").is_none()
        );
        assert!(find_matching_domain(&domains(&["*"]), "anything.com").is_none());
        assert!(find_matching_domain(&domains(&["*."]), "example.com").is_none());
    }

    fn network_with_secret(domain: &str, name: &str, value: &str) -> NetworkSettings {
        NetworkSettings {
            domains: vec![NetworkDomain {
                domain: domain.to_owned(),
                secrets: vec![NetworkSecret {
                    name: name.to_owned(),
                    value: value.to_owned(),
                }],
            }],
        }
    }

    #[test]
    fn validates_patterns_before_they_are_saved() {
        let valid = NetworkSettings {
            domains: vec![
                NetworkDomain {
                    domain: "api.example.com".to_owned(),
                    secrets: vec![],
                },
                NetworkDomain {
                    domain: "*.example.org".to_owned(),
                    secrets: vec![],
                },
                NetworkDomain {
                    domain: "docs.example.net".to_owned(),
                    secrets: vec![],
                },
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
                domains: vec![NetworkDomain {
                    domain: invalid.to_owned(),
                    secrets: vec![],
                }],
            };
            let error = settings
                .validate()
                .expect_err("invalid patterns must be rejected");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn rejects_duplicate_domains() {
        let settings = NetworkSettings {
            domains: vec![
                NetworkDomain {
                    domain: "api.example.com".to_owned(),
                    secrets: vec![],
                },
                NetworkDomain {
                    domain: "api.example.com".to_owned(),
                    secrets: vec![],
                },
            ],
        };

        assert_eq!(
            settings
                .validate()
                .expect_err("duplicate domains must be rejected")
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn validates_secrets_before_they_are_saved() {
        let valid = network_with_secret("api.github.com", "github-token", "abc123");
        assert!(valid.validate().is_ok());

        for invalid in [
            NetworkSecret {
                name: String::new(),
                value: "abc".to_owned(),
            },
            NetworkSecret {
                name: "has space".to_owned(),
                value: "abc".to_owned(),
            },
            NetworkSecret {
                name: "has.dot".to_owned(),
                value: "abc".to_owned(),
            },
            NetworkSecret {
                name: "token".to_owned(),
                value: String::new(),
            },
            NetworkSecret {
                name: "token".to_owned(),
                value: "line\nbreak".to_owned(),
            },
        ] {
            let settings = NetworkSettings {
                domains: vec![NetworkDomain {
                    domain: "api.example.com".to_owned(),
                    secrets: vec![invalid],
                }],
            };
            let error = settings
                .validate()
                .expect_err("invalid secrets must be rejected");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }

        let duplicates = NetworkSettings {
            domains: vec![
                NetworkDomain {
                    domain: "api.example.com".to_owned(),
                    secrets: vec![NetworkSecret {
                        name: "token".to_owned(),
                        value: "one".to_owned(),
                    }],
                },
                NetworkDomain {
                    domain: "api.example.org".to_owned(),
                    secrets: vec![NetworkSecret {
                        name: "token".to_owned(),
                        value: "two".to_owned(),
                    }],
                },
            ],
        };
        assert_eq!(
            duplicates
                .validate()
                .expect_err("duplicate names must be rejected")
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn resolves_secret_placeholders_in_header_values() {
        let network = network_with_secret("api.example.com", "token", "abc123");

        let (value, used) = resolve_secrets(
            "Bearer {{secret:token}} and {{secret: token}}",
            &network.domains[0],
        )
        .expect("resolve secret");

        assert_eq!(value, "Bearer abc123 and abc123");
        assert!(used);
    }

    #[test]
    fn substitutes_secrets_when_building_request_headers() {
        let network = network_with_secret("api.example.com", "token", "abc123");
        let headers = BTreeMap::from([(
            "authorization".to_owned(),
            "Bearer {{secret:token}}".to_owned(),
        )]);

        let (headers, used) = parse_headers(&headers, &network.domains[0]).expect("build headers");

        assert_eq!(headers["authorization"], "Bearer abc123");
        assert!(used);
    }

    #[test]
    fn rejects_missing_or_foreign_secrets() {
        let network = network_with_secret("api.example.com", "token", "abc123");
        let domain = &network.domains[0];
        let other = NetworkDomain {
            domain: "evil.com".to_owned(),
            secrets: vec![],
        };

        let missing =
            resolve_secrets("Bearer {{secret:other}}", domain).expect_err("missing secret");
        assert_eq!(missing.kind(), io::ErrorKind::PermissionDenied);

        let foreign =
            resolve_secrets("Bearer {{secret:token}}", &other).expect_err("foreign secret");
        assert_eq!(foreign.kind(), io::ErrorKind::PermissionDenied);

        let unterminated =
            resolve_secrets("Bearer {{secret:token", domain).expect_err("unterminated placeholder");
        assert_eq!(unterminated.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn leaves_values_without_placeholders_unchanged() {
        let (value, used) =
            resolve_secrets("Bearer literal", &NetworkDomain::default()).expect("no placeholders");

        assert_eq!(value, "Bearer literal");
        assert!(!used);
    }

    #[test]
    fn canonicalizes_hosts_and_patterns() {
        assert!(find_matching_domain(&domains(&["münich.com"]), "münich.com").is_some());
        assert!(find_matching_domain(&domains(&["api.example.com"]), "API.Example.COM").is_some());
        assert!(find_matching_domain(&domains(&["api.example.com"]), "API.Example.COM.").is_some());
    }

    #[test]
    fn checks_saved_network_dependencies_for_an_app() {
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
                    domains: vec![NetworkDomain {
                        domain: "*.example.com".to_owned(),
                        secrets: vec![NetworkSecret {
                            name: "example-token".to_owned(),
                            value: "s3cret".to_owned(),
                        }],
                    }],
                },
                ..AppSettings::default()
            },
        ))
        .expect("put settings");

        let checked = tauri::async_runtime::block_on(check_dependencies(
            &ctx,
            &app_id,
            &[
                NetworkDependency {
                    domain: "api.example.com".to_owned(),
                    secrets: vec!["example-token".to_owned(), "missing".to_owned()],
                },
                NetworkDependency {
                    domain: "example.com".to_owned(),
                    secrets: vec!["example-token".to_owned()],
                },
                NetworkDependency {
                    domain: "evil.com".to_owned(),
                    secrets: vec![],
                },
            ],
        ))
        .expect("check dependencies");

        assert_eq!(
            checked,
            [
                NetworkDependencyResult {
                    domain: true,
                    secrets: vec![true, false],
                },
                NetworkDependencyResult {
                    domain: false,
                    secrets: vec![false],
                },
                NetworkDependencyResult {
                    domain: false,
                    secrets: vec![],
                },
            ]
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn an_empty_allowlist_blocks_every_host() {
        assert!(find_matching_domain(&[], "example.com").is_none());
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
    fn reads_only_up_to_the_body_limit_from_a_chunked_response() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let address = listener.local_addr().expect("read test address");
        let chunk = vec![b'a'; 1024 * 1024];
        let chunk_size = format!("{:x}\r\n", chunk.len());

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n",
            );

            for _ in 0..=MAX_RESPONSE_BYTES / chunk.len() {
                if stream.write_all(chunk_size.as_bytes()).is_err()
                    || stream.write_all(&chunk).is_err()
                    || stream.write_all(b"\r\n").is_err()
                {
                    return;
                }
            }

            let _ = stream.write_all(b"0\r\n\r\n");
        });

        let (body, truncated) = tauri::async_runtime::block_on(async {
            let mut response = reqwest::Client::new()
                .get(format!("http://{address}/large"))
                .send()
                .await
                .expect("send request");

            assert!(response.content_length().is_none());
            read_body(&mut response).await.expect("read body")
        });

        assert_eq!(body.len(), MAX_RESPONSE_BYTES);
        assert!(truncated);
        server.join().expect("join test server");
    }

    #[test]
    fn defaults_an_empty_method_to_get() {
        assert_eq!(parse_method("").expect("method"), Method::GET);
        assert_eq!(parse_method("post").expect("method"), Method::POST);
        assert!(parse_method("not a method").is_err());
    }
}
