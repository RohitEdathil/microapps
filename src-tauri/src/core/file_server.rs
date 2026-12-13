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

use super::context::Context;
use crate::services::{
    apps::{APP_ID_PREFIX, source_dir},
    editor::session_source_dir,
};

/// URI scheme used to serve app sources to sandboxed iframes.
pub const SCHEME: &str = "microapp";

/// Entry point served when the request path names only an app.
pub const INDEX_FILE: &str = "index.html";

/// Illustration the host shows on an app's card, when the app provides one.
pub const BANNER_FILE: &str = "banner.svg";

/// First path segment reserved for runtime-provided assets shared by every app.
pub const PLATFORM_SEGMENT: &str = "platform";

/// First path segment reserved for draft sessions, followed by an app id.
pub const SESSION_SEGMENT: &str = "editsession";

/// Default card illustration served from the platform directory.
pub const DEFAULT_BANNER_PATH: &str = "svg/default_banner.svg";

/// Platform directory inside the bundled resources.
pub(crate) const PLATFORM_RESOURCE_PATH: &str = "resources/platform";

/// URL of an app's `index.html`.
pub fn build_source_url(app_id: &str) -> String {
    build_asset_url(app_id, INDEX_FILE)
}

/// URL of an app's card banner.
pub fn build_banner_url(app_id: &str) -> String {
    build_asset_url(app_id, BANNER_FILE)
}

/// URL of an app's draft `index.html`, under the `editsession` segment.
pub fn build_session_url(app_id: &str) -> String {
    format!("{}/{SESSION_SEGMENT}/{app_id}/{INDEX_FILE}", base_url())
}

/// URL of the runtime-provided default card banner.
pub fn build_default_banner_url() -> String {
    format!("{}/{PLATFORM_SEGMENT}/{DEFAULT_BANNER_PATH}", base_url())
}

/// URL of one file inside an app's source directory.
fn build_asset_url(app_id: &str, file: &str) -> String {
    format!("{}/{app_id}/{file}", base_url())
}

/// Base URL of the source protocol on this platform.
fn base_url() -> &'static str {
    if cfg!(any(windows, target_os = "android")) {
        "http://microapp.localhost"
    } else {
        "microapp://localhost"
    }
}

/// Serves one request from the custom `microapp://` protocol.
pub fn serve<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let platform_dir = app
        .path()
        .resolve(PLATFORM_RESOURCE_PATH, BaseDirectory::Resource)
        .expect("failed to resolve the platform resources");

    tauri::async_runtime::spawn(async move {
        let ctx = app.try_state::<Context>().expect("Context is not managed");

        let response = serve_request(&ctx, &platform_dir, request).await;

        responder.respond(response);
    });
}

async fn serve_request(
    ctx: &Context,
    platform_dir: &Path,
    mut request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let request_path = request.uri().path().to_owned();

    let (root, path) = match parse_request_path(&request_path) {
        Some(RequestTarget::App { id, path }) => match source_dir(ctx, &id) {
            Ok(root) => (root, path),
            Err(error) => {
                log::warn!("failed to serve source path `{request_path}`: {error}");
                return error_response(StatusCode::NOT_FOUND, "source file not found");
            }
        },
        Some(RequestTarget::Session { id, path }) => match session_source_dir(ctx, &id) {
            Ok(root) => (root, path),
            Err(error) => {
                log::warn!("failed to serve session path `{request_path}`: {error}");
                return error_response(StatusCode::NOT_FOUND, "session not found");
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
    /// A file inside one app's open draft session.
    Session { id: String, path: String },
    /// A file inside the runtime's shared platform directory.
    Platform { path: String },
}

/// Parses a protocol path into the app, session or platform target it names.
fn parse_request_path(path: &str) -> Option<RequestTarget> {
    let path = path.trim_start_matches('/');
    let (segment, rest) = path.split_once('/').unwrap_or((path, ""));

    if segment.is_empty() {
        return None;
    }

    if segment == PLATFORM_SEGMENT {
        return Some(RequestTarget::Platform {
            path: format!("/{rest}"),
        });
    }

    if segment == SESSION_SEGMENT {
        let (id, path) = rest.split_once('/').unwrap_or((rest, ""));

        if id.is_empty() {
            return None;
        }

        return Some(RequestTarget::Session {
            id: id.to_owned(),
            path: format!("/{path}"),
        });
    }

    if segment.starts_with(APP_ID_PREFIX) {
        return Some(RequestTarget::App {
            id: segment.to_owned(),
            path: format!("/{rest}"),
        });
    }

    None
}

fn error_response(status: StatusCode, message: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .body(message.as_bytes().to_vec())
        .expect("valid error response")
}

/// Policy applied to every app document; only its own assets may load.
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
         base-uri 'none'; \
         frame-ancestors {};",
        frame_ancestors()
    )
}

/// Origins allowed to embed an app. The host window is the only ancestor, so
/// the app cannot be framed by a web page on Windows.
fn frame_ancestors() -> &'static str {
    if cfg!(debug_assertions) {
        "tauri: http://tauri.localhost http://localhost:1420"
    } else {
        "tauri: http://tauri.localhost"
    }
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
    use std::path::PathBuf;

    use super::*;
    use crate::services::editor;
    use uuid::Uuid;

    const APP_ID: &str = "microapp-00000000-0000-0000-0000-000000000001";
    const SESSION_PATH: &str = "editsession/microapp-00000000-0000-0000-0000-000000000001";

    fn temp_data_dir() -> PathBuf {
        std::env::temp_dir().join(format!(
            "microapps-test-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ))
    }

    fn context(data_dir: &Path) -> Context {
        Context::for_test(data_dir)
    }

    fn request(path: &str) -> Request<Vec<u8>> {
        Request::builder()
            .uri(path)
            .body(Vec::new())
            .expect("valid request")
    }

    /// Serves one protocol path through the store.
    fn serve(ctx: &Context, platform_dir: &Path, path: &str) -> Response<Vec<u8>> {
        tauri::async_runtime::block_on(serve_request(ctx, platform_dir, request(path)))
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
        let ctx = context(&data_dir);

        let response = serve(&ctx, &platform_dir, &format!("/{APP_ID}/index.html"));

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

        let index = serve(&ctx, &platform_dir, &format!("/{APP_ID}"));
        assert_eq!(index.body().as_slice(), b"<h1>hello</h1>");

        let escaped = serve(&ctx, &platform_dir, &format!("/{APP_ID}/../../secret.txt"));
        assert_eq!(escaped.status(), StatusCode::NOT_FOUND);

        std::fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn serves_open_session_sources() {
        let data_dir = temp_data_dir();
        let source_dir = data_dir.join("apps").join(APP_ID).join("src");
        std::fs::create_dir_all(&source_dir).expect("create source dir");
        std::fs::write(source_dir.join(INDEX_FILE), b"<h1>live</h1>").expect("write index");

        let platform_dir = data_dir.join(PLATFORM_SEGMENT);
        let ctx = context(&data_dir);

        let session = tauri::async_runtime::block_on(editor::start_session(&ctx, APP_ID))
            .expect("start session");
        assert_eq!(session.app_id, APP_ID);

        tauri::async_runtime::block_on(editor::write_file(
            &ctx,
            &session.app_id,
            INDEX_FILE,
            "<h1>draft</h1>",
        ))
        .expect("write draft index");

        let index = serve(&ctx, &platform_dir, &format!("/{SESSION_PATH}"));
        assert_eq!(index.status(), StatusCode::OK);
        assert_eq!(index.body().as_slice(), b"<h1>draft</h1>");

        tauri::async_runtime::block_on(editor::write_file(
            &ctx,
            &session.app_id,
            "notes.txt",
            "draft",
        ))
        .expect("write draft file");

        let notes = serve(&ctx, &platform_dir, &format!("/{SESSION_PATH}/notes.txt"));
        assert_eq!(notes.body().as_slice(), b"draft");

        // The app's own source is untouched while the draft is served.
        let source = serve(&ctx, &platform_dir, &format!("/{APP_ID}/index.html"));
        assert_eq!(source.body().as_slice(), b"<h1>live</h1>");

        tauri::async_runtime::block_on(editor::end_session(&ctx, &session.app_id))
            .expect("end session");

        let closed = serve(&ctx, &platform_dir, &format!("/{SESSION_PATH}/index.html"));
        assert_eq!(closed.status(), StatusCode::NOT_FOUND);

        std::fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_unknown_sessions() {
        let data_dir = temp_data_dir();
        std::fs::create_dir_all(&data_dir).expect("create temp data dir");
        let ctx = context(&data_dir);

        let response = serve(
            &ctx,
            &data_dir.join(PLATFORM_SEGMENT),
            &format!("/{SESSION_PATH}/index.html"),
        );

        assert_eq!(response.status(), StatusCode::NOT_FOUND);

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
            parse_request_path(&format!("/{SESSION_PATH}/index.html")),
            Some(RequestTarget::Session {
                id: APP_ID.to_owned(),
                path: "/index.html".to_owned(),
            })
        );
        assert_eq!(
            parse_request_path(&format!("/{SESSION_PATH}")),
            Some(RequestTarget::Session {
                id: APP_ID.to_owned(),
                path: "/".to_owned(),
            })
        );
        assert!(parse_request_path("/editsession").is_none());
        assert!(parse_request_path("/editsession/").is_none());
        assert_eq!(
            parse_request_path("/platform/scripts/bridge.js"),
            Some(RequestTarget::Platform {
                path: "/scripts/bridge.js".to_owned(),
            })
        );
        assert!(parse_request_path("/").is_none());
        assert!(parse_request_path("/unknown/index.html").is_none());
    }

    #[test]
    fn builds_urls() {
        let url = build_default_banner_url();
        assert!(
            url.ends_with("/platform/svg/default_banner.svg"),
            "unexpected default banner URL: {url}"
        );

        let session_url = build_session_url(APP_ID);
        assert!(
            session_url.ends_with(&format!("/{SESSION_PATH}/{INDEX_FILE}")),
            "unexpected session URL: {session_url}"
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

        let ctx = context(&data_dir);

        let response = serve(&ctx, &platform_dir, "/platform/scripts/bridge.js");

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
        let ctx = context(&data_dir);

        let response = serve(&ctx, &data_dir, "/");

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn app_responses_allow_only_the_host_to_frame_them() {
        let data_dir = temp_data_dir();
        let source_dir = data_dir.join("apps").join(APP_ID).join("src");
        std::fs::create_dir_all(&source_dir).expect("create source dir");
        std::fs::write(source_dir.join(INDEX_FILE), b"<h1>hello</h1>").expect("write index");

        let ctx = context(&data_dir);
        let response = serve(
            &ctx,
            &data_dir.join(PLATFORM_SEGMENT),
            &format!("/{APP_ID}/index.html"),
        );

        let csp = response
            .headers()
            .get("content-security-policy")
            .expect("app CSP header")
            .to_str()
            .expect("utf-8 CSP");
        let frame_ancestors = csp
            .split(';')
            .map(str::trim)
            .find(|directive| directive.starts_with("frame-ancestors"))
            .expect("frame-ancestors directive");

        // `'none'` would also block the host window that embeds the app.
        assert!(frame_ancestors.contains("tauri:"));
        assert!(frame_ancestors.contains("http://tauri.localhost"));
        assert!(!frame_ancestors.contains('*'));
        assert!(!frame_ancestors.contains("'none'"));

        std::fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn host_csp_limits_frames_to_app_schemes() {
        let config: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tauri.conf.json"))
                .expect("read tauri config"),
        )
        .expect("parse tauri config");

        for key in ["csp", "devCsp"] {
            let csp = config["app"]["security"][key]
                .as_str()
                .unwrap_or_else(|| panic!("{key} is configured"));
            let frame_src = csp
                .split(';')
                .map(str::trim)
                .find(|directive| directive.starts_with("frame-src"))
                .unwrap_or_else(|| panic!("{key} sets frame-src"));

            assert!(frame_src.contains("microapp:"));
            assert!(frame_src.contains("http://microapp.localhost"));
            // Any other scheme or wildcard would let an app frame navigate away.
            assert!(!frame_src.contains('*'));
            for source in frame_src.split_whitespace().skip(1) {
                assert!(
                    source == "microapp:" || source == "http://microapp.localhost",
                    "unexpected frame source: {source}"
                );
            }
        }

        let csp = config["app"]["security"]["csp"]
            .as_str()
            .expect("host CSP configured");
        assert!(csp.contains("object-src 'none'"));
        assert!(csp.contains("base-uri 'none'"));
        assert!(csp.contains("form-action 'none'"));
        assert!(csp.contains("connect-src ipc: http://ipc.localhost"));

        // Desktop dev loads the Vite page directly, so its CSP lives in the HTML.
        let dev_html =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../index.html"))
                .expect("read host index.html");
        assert!(dev_html.contains("http-equiv=\"Content-Security-Policy\""));
        assert!(dev_html.contains("frame-src microapp: http://microapp.localhost"));
    }
}
