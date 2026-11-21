use std::path::Path;

use http_body_util::BodyExt;
use tauri::{
    Manager, Runtime, UriSchemeContext, UriSchemeResponder,
    http::{
        HeaderValue, Request, Response, StatusCode, Uri,
        header::{self, HeaderName},
    },
    path::BaseDirectory,
};
use tower::ServiceExt;
use tower_http::services::ServeDir;

use crate::services::apps::AppService;

/// URI scheme used to serve app sources to sandboxed iframes.
pub const SCHEME: &str = "microapp";

/// Entry point served when the request path names only an app.
pub const INDEX_FILE: &str = "index.html";

/// Illustration the host shows on an app's card, when the app provides one.
pub const BANNER_FILE: &str = "banner.svg";

/// First path segment reserved for runtime-provided assets shared by every app.
pub const PLATFORM_SEGMENT: &str = "platform";

/// Default card illustration served from the platform directory.
pub const DEFAULT_BANNER_PATH: &str = "svg/default_banner.svg";

/// Platform directory inside the bundled resources.
const PLATFORM_RESOURCE_PATH: &str = "resources/platform";

/// URL of an app's `index.html`.
pub fn build_source_url(app_id: &str) -> String {
    build_asset_url(app_id, INDEX_FILE)
}

/// URL of an app's card banner.
pub fn build_banner_url(app_id: &str) -> String {
    build_asset_url(app_id, BANNER_FILE)
}

/// URL of the runtime-provided default card banner.
pub fn build_default_banner_url() -> String {
    format!("{}/{PLATFORM_SEGMENT}/{DEFAULT_BANNER_PATH}", base_url())
}

/// URL of one file inside an app's source directory.
///
/// App ids are URL-safe by construction (see `AppService::app_dir`), so the id
/// can be inserted into the path directly.
fn build_asset_url(app_id: &str, file: &str) -> String {
    format!("{}/{app_id}/{file}", base_url())
}

/// Base URL of the app source protocol on the current platform.
///
/// Windows and Android serve custom schemes from `<scheme>.localhost` over
/// HTTP, while macOS, iOS and Linux use `<scheme>://localhost`.
fn base_url() -> &'static str {
    if cfg!(any(windows, target_os = "android")) {
        "http://microapp.localhost"
    } else {
        "microapp://localhost"
    }
}

/// Serves one request from the custom `microapp://` protocol.
///
/// App paths have the shape `/<app-id>/<file>`; an empty `<file>` serves the
/// app's `index.html`. Paths starting with `/platform/` serve runtime-provided
/// assets shared by every app. `ServeDir` handles path sanitization, MIME types
/// and ranges.
pub fn serve<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let platform_dir = app
        .path()
        .resolve(PLATFORM_RESOURCE_PATH, BaseDirectory::Resource);

    tauri::async_runtime::spawn(async move {
        let response = match (app.try_state::<AppService>(), platform_dir) {
            (Some(service), Ok(platform_dir)) => {
                serve_request(&service, &platform_dir, request).await
            }
            (None, _) => error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "app service is unavailable",
            ),
            (_, Err(error)) => {
                log::warn!("failed to resolve the platform directory: {error}");
                error_response(StatusCode::INTERNAL_SERVER_ERROR, "platform is unavailable")
            }
        };

        responder.respond(response);
    });
}

async fn serve_request(
    service: &AppService,
    platform_dir: &Path,
    mut request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let request_path = request.uri().path().to_owned();

    let (root, path) = match parse_request_path(&request_path) {
        Some(RequestTarget::App { id, path }) => match service.source_dir(&id) {
            Ok(root) => (root, path),
            Err(error) => {
                log::warn!("failed to serve source path `{request_path}`: {error}");
                return error_response(StatusCode::NOT_FOUND, "source file not found");
            }
        },
        Some(RequestTarget::Platform { path }) => (platform_dir.to_path_buf(), path),
        None => return error_response(StatusCode::BAD_REQUEST, "invalid source path"),
    };

    let Ok(uri) = path.parse::<Uri>() else {
        return error_response(StatusCode::BAD_REQUEST, "invalid source path");
    };
    *request.uri_mut() = uri;

    let response = ServeDir::new(root)
        .oneshot(request)
        .await
        .expect("ServeDir is infallible");

    if response.status().is_server_error() {
        log::warn!(
            "failed to serve source path `{request_path}`: {}",
            response.status()
        );
    }

    let (mut parts, body) = response.into_parts();
    let body = match body.collect().await {
        Ok(body) => body.to_bytes(),
        Err(error) => {
            log::warn!("failed to read source path `{request_path}`: {error}");
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to read source file",
            );
        }
    };

    // Security headers
    parts
        .headers
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    parts.headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    parts.headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    parts.headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_str(&app_csp()).expect("valid CSP header"),
    );

    Response::from_parts(parts, body.to_vec())
}

/// A request target resolved from a protocol path.
#[derive(Debug, PartialEq, Eq)]
enum RequestTarget {
    /// A file inside one app's source directory.
    App { id: String, path: String },
    /// A file inside the runtime's shared platform directory.
    Platform { path: String },
}

/// Parses a protocol path into the app or platform target it names.
fn parse_request_path(path: &str) -> Option<RequestTarget> {
    let path = path.trim_start_matches('/');
    let (segment, rest) = path.split_once('/').unwrap_or((path, ""));

    if segment.is_empty() {
        return None;
    }

    let path = format!("/{rest}");

    if segment == PLATFORM_SEGMENT {
        Some(RequestTarget::Platform { path })
    } else {
        Some(RequestTarget::App {
            id: segment.to_owned(),
            path,
        })
    }
}

fn error_response(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(message.as_bytes().to_vec())
        .expect("valid error response")
}

/// Policy applied to every app document.
///
/// Apps may only load their own bundled assets. Network access, forms and
/// navigation are disabled; the runtime bridge is exposed by the host page.
///
/// The app iframe is sandboxed without `allow-same-origin`, so its document
/// origin is opaque. `'self'` alone is therefore not enough to allow the
/// app's own files; the protocol origin is listed explicitly.
fn app_csp() -> String {
    let source = asset_source();

    format!(
        "default-src 'none'; \
         script-src 'self' {source}; \
         style-src 'self' {source} 'unsafe-inline'; \
         img-src 'self' {source} data:; \
         font-src 'self' {source}; \
         media-src 'self' {source}; \
         connect-src 'none'; \
         form-action 'none'; \
         base-uri 'none';"
    )
}

/// CSP source that matches the protocol serving this platform's app assets.
fn asset_source() -> &'static str {
    if cfg!(any(windows, target_os = "android")) {
        "http://microapp.localhost"
    } else {
        // Scheme sources match every URL using the custom scheme.
        "microapp:"
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;
    use crate::core::config::Config;

    const APP_ID: &str = "microapp:00000000-0000-0000-0000-000000000001";

    fn temp_data_dir() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock before unix epoch")
            .as_nanos();

        std::env::temp_dir().join(format!("microapps-test-{}-{stamp}", std::process::id()))
    }

    fn request(path: &str) -> Request<Vec<u8>> {
        Request::builder()
            .uri(path)
            .body(Vec::new())
            .expect("valid request")
    }

    #[test]
    fn serves_files_under_the_app_source() {
        let data_dir = temp_data_dir();
        let app_dir = data_dir.join("apps").join(APP_ID);
        let source_dir = app_dir.join("src");

        std::fs::create_dir_all(&source_dir).expect("create source dir");
        std::fs::write(app_dir.join("metadata.json"), r#"{"name":"First App"}"#)
            .expect("write metadata");
        std::fs::write(source_dir.join(INDEX_FILE), b"<h1>hello</h1>").expect("write index");
        std::fs::write(data_dir.join("apps").join("secret.txt"), b"secret").expect("write secret");

        let platform_dir = data_dir.join(PLATFORM_SEGMENT);
        let service = AppService::new(
            &Config {
                data_dir: data_dir.clone(),
            },
            data_dir.join("base_app"),
        );

        let response = tauri::async_runtime::block_on(serve_request(
            &service,
            &platform_dir,
            request(&format!("/{APP_ID}/index.html")),
        ));

        assert_eq!(response.body().as_slice(), b"<h1>hello</h1>");
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .expect("content type")
                .to_str()
                .expect("utf-8 header"),
            "text/html"
        );

        let index = tauri::async_runtime::block_on(serve_request(
            &service,
            &platform_dir,
            request(&format!("/{APP_ID}")),
        ));
        assert_eq!(index.body().as_slice(), b"<h1>hello</h1>");

        let escaped = tauri::async_runtime::block_on(serve_request(
            &service,
            &platform_dir,
            request(&format!("/{APP_ID}/../../secret.txt")),
        ));
        assert_eq!(escaped.status(), StatusCode::NOT_FOUND);

        std::fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn parses_request_path() {
        let app = |path: &str| {
            Some(RequestTarget::App {
                id: APP_ID.to_owned(),
                path: path.to_owned(),
            })
        };

        assert_eq!(parse_request_path(&format!("/{APP_ID}")), app("/"));
        assert_eq!(
            parse_request_path(&format!("/{APP_ID}/index.html")),
            app("/index.html")
        );
        assert_eq!(
            parse_request_path(&format!("/{APP_ID}/assets/app.js")),
            app("/assets/app.js")
        );
        assert_eq!(
            parse_request_path(&format!("/{APP_ID}/a%20b.txt")),
            app("/a%20b.txt")
        );
        assert_eq!(
            parse_request_path("/platform/scripts/bridge.js"),
            Some(RequestTarget::Platform {
                path: "/scripts/bridge.js".to_owned(),
            })
        );
        assert!(parse_request_path("/").is_none());
    }

    #[test]
    fn builds_default_banner_url() {
        let url = build_default_banner_url();

        assert!(
            url.ends_with("/platform/svg/default_banner.svg"),
            "unexpected default banner URL: {url}"
        );
    }

    #[test]
    fn serves_platform_assets() {
        let data_dir = temp_data_dir();
        let platform_dir = data_dir.join(PLATFORM_SEGMENT);
        let bridge_path = platform_dir.join("scripts").join("bridge.js");

        std::fs::create_dir_all(bridge_path.parent().expect("bridge parent"))
            .expect("create platform directory");
        std::fs::write(&bridge_path, b"// bridge").expect("write bridge");

        let service = AppService::new(
            &Config {
                data_dir: data_dir.clone(),
            },
            data_dir.join("base_app"),
        );

        let response = tauri::async_runtime::block_on(serve_request(
            &service,
            &platform_dir,
            request("/platform/scripts/bridge.js"),
        ));

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body().as_slice(), b"// bridge");

        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .expect("content type")
            .to_str()
            .expect("utf-8 header");
        assert!(
            content_type.starts_with("text/javascript")
                || content_type.starts_with("application/javascript"),
            "unexpected content type: {content_type}"
        );

        std::fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_missing_app_id() {
        let data_dir = temp_data_dir();
        let response = tauri::async_runtime::block_on(serve_request(
            &AppService::new(
                &Config {
                    data_dir: data_dir.clone(),
                },
                data_dir.join("base_app"),
            ),
            &data_dir.join(PLATFORM_SEGMENT),
            request("/"),
        ));

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
