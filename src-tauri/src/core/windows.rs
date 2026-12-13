//! Windows that host a single app.

use std::sync::atomic::{AtomicU64, Ordering};

use log::warn;
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

use crate::services::apps::App;

/// Prefix for windows that host one app.
const APP_WINDOW_LABEL_PREFIX: &str = "app-";

/// Prefix for windows that host one edit session.
const SESSION_WINDOW_LABEL_PREFIX: &str = "session-";

/// Prefix for windows that host one app's settings.
const SETTINGS_WINDOW_LABEL_PREFIX: &str = "settings-";

/// Settings sections and the items each one highlights.
const SETTINGS_TARGETS: &[(&str, &[&str])] = &[
    ("general", &["name", "description"]),
    ("database", &["agent-live-data-access", "delete-database"]),
    ("network", &["allowed-domains"]),
];

/// Distinguishes consecutive settings routes so an open window always retargets.
static SETTINGS_ROUTE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Initial app window size, in logical pixels.
const APP_WINDOW_WIDTH: f64 = 980.0;
const APP_WINDOW_HEIGHT: f64 = 720.0;

/// Minimum app window size, in logical pixels.
const APP_WINDOW_MIN_WIDTH: f64 = 420.0;
const APP_WINDOW_MIN_HEIGHT: f64 = 320.0;

/// Opens `app` in its own window, or focuses it.
pub fn open_app<R: Runtime>(app_handle: &AppHandle<R>, app: &App) -> tauri::Result<()> {
    open_window(
        app_handle,
        format!("{APP_WINDOW_LABEL_PREFIX}{}", app.id),
        format!("index.html#/app?appId={}", app.id),
        app.name.clone(),
    )
}

/// Opens the edit window for `app`, or focuses it.
pub fn open_session<R: Runtime>(app_handle: &AppHandle<R>, app: &App) -> tauri::Result<()> {
    open_window(
        app_handle,
        session_window_label(&app.id),
        format!("index.html#/session?appId={}", app.id),
        format!("{} — Editing", app.name),
    )
}

/// Opens the settings window for `app`, or retargets and focuses it.
pub fn open_settings<R: Runtime>(
    app_handle: &AppHandle<R>,
    app: &App,
    section: Option<&str>,
    item: Option<&str>,
) -> Result<(), String> {
    let sequence = SETTINGS_ROUTE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    validate_settings_target(section, item)?;

    open_window(
        app_handle,
        format!("{SETTINGS_WINDOW_LABEL_PREFIX}{}", app.id),
        format!(
            "index.html#{}",
            settings_route(&app.id, section, item, sequence)
        ),
        format!("{} — Settings", app.name),
    )
    .map_err(|error| error.to_string())
}

/// Rejects settings targets the settings page cannot show.
fn validate_settings_target(section: Option<&str>, item: Option<&str>) -> Result<(), String> {
    if let Some(section) = section {
        let Some((_, items)) = SETTINGS_TARGETS
            .iter()
            .find(|(known_section, _)| *known_section == section)
        else {
            return Err(format!("unknown settings section `{section}`"));
        };

        if let Some(item) = item
            && !items.contains(&item)
        {
            return Err(format!(
                "unknown settings item `{item}` for section `{section}`"
            ));
        }
    } else if let Some(item) = item
        && !SETTINGS_TARGETS
            .iter()
            .any(|(_, items)| items.contains(&item))
    {
        return Err(format!("unknown settings item `{item}`"));
    }

    Ok(())
}

/// Hash route of the settings page for `app_id`.
///
/// `sequence` keeps each route distinct so an open window retargets instead of
/// trusting a stale fragment.
fn settings_route(
    app_id: &str,
    section: Option<&str>,
    item: Option<&str>,
    sequence: u64,
) -> String {
    let mut route = format!("/settings?appId={app_id}&t={sequence}");

    if let Some(section) = section {
        route.push_str("&section=");
        route.push_str(section);
    }

    if let Some(item) = item {
        route.push_str("&item=");
        route.push_str(item);
    }

    route
}

/// Closes the edit window for `app_id`, if it is open.
pub fn close_session<R: Runtime>(app_handle: &AppHandle<R>, app_id: &str) {
    let Some(window) = app_handle.get_webview_window(&session_window_label(app_id)) else {
        return;
    };

    if let Err(error) = window.close() {
        warn!("failed to close the edit window for `{app_id}`: {error}");
    }
}

/// Label of the edit window for `app_id`.
fn session_window_label(app_id: &str) -> String {
    format!("{SESSION_WINDOW_LABEL_PREFIX}{app_id}")
}

/// Opens a window, or focuses the existing one and retargets it if needed.
fn open_window<R: Runtime>(
    app_handle: &AppHandle<R>,
    label: String,
    route: String,
    title: String,
) -> tauri::Result<()> {
    let fragment = route
        .split_once('#')
        .map_or(route.as_str(), |(_, rest)| rest);

    if let Some(window) = app_handle.get_webview_window(&label) {
        let mut url = window.url()?;

        if url.fragment() != Some(fragment) {
            url.set_fragment(Some(fragment));
            window.navigate(url)?;
        }

        let _ = window.unminimize();
        return window.set_focus();
    }

    WebviewWindowBuilder::new(app_handle, label, WebviewUrl::App(route.into()))
        .title(title)
        .inner_size(APP_WINDOW_WIDTH, APP_WINDOW_HEIGHT)
        .min_inner_size(APP_WINDOW_MIN_WIDTH, APP_WINDOW_MIN_HEIGHT)
        .center()
        .build()?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{settings_route, validate_settings_target};

    #[test]
    fn settings_route_carries_sequence_and_target() {
        assert_eq!(
            settings_route(
                "microapp-test",
                Some("database"),
                Some("delete-database"),
                7
            ),
            "/settings?appId=microapp-test&t=7&section=database&item=delete-database"
        );
    }

    #[test]
    fn settings_route_omits_missing_target() {
        assert_eq!(
            settings_route("microapp-test", None, None, 0),
            "/settings?appId=microapp-test&t=0"
        );
    }

    #[test]
    fn accepts_known_settings_targets() {
        for (section, items) in super::SETTINGS_TARGETS {
            assert!(validate_settings_target(Some(section), None).is_ok());

            for item in *items {
                assert!(validate_settings_target(Some(section), Some(item)).is_ok());
            }
        }

        assert!(validate_settings_target(None, Some("delete-database")).is_ok());
    }

    #[test]
    fn rejects_unknown_or_injected_settings_targets() {
        assert!(validate_settings_target(Some("unknown"), None).is_err());
        assert!(validate_settings_target(Some("general&appId=other"), None).is_err());
        assert!(validate_settings_target(Some("general"), Some("allowed-domains")).is_err());
        assert!(validate_settings_target(None, Some("unknown")).is_err());
        assert!(
            validate_settings_target(Some("general&appId=other"), Some("name")).is_err(),
            "a crafted section must be rejected before it reaches the route"
        );
    }
}
