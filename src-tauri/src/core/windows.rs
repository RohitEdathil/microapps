//! Windows that host a single app.

use log::warn;
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

use crate::services::apps::App;

/// Prefix for windows that host one app.
const APP_WINDOW_LABEL_PREFIX: &str = "app-";

/// Prefix for windows that host one edit session.
const SESSION_WINDOW_LABEL_PREFIX: &str = "session-";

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

/// Opens a window, or focuses the existing window with `label`.
fn open_window<R: Runtime>(
    app_handle: &AppHandle<R>,
    label: String,
    route: String,
    title: String,
) -> tauri::Result<()> {
    if let Some(window) = app_handle.get_webview_window(&label) {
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
