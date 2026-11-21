//! Windows that host a single app.

use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

use crate::services::apps::App;

/// Prefix on the label of every window that hosts a single app.
///
/// App window labels are matched by the `app-*` pattern in the capabilities.
const APP_WINDOW_LABEL_PREFIX: &str = "app-";

/// Initial size of an app window, in logical pixels.
const APP_WINDOW_WIDTH: f64 = 980.0;
const APP_WINDOW_HEIGHT: f64 = 720.0;

/// Smallest size an app window can be resized to, in logical pixels.
const APP_WINDOW_MIN_WIDTH: f64 = 420.0;
const APP_WINDOW_MIN_HEIGHT: f64 = 320.0;

/// Opens `app` in its own window, or focuses its existing window.
///
/// Windows are labelled after the app, so each app has at most one window.
pub fn open<R: Runtime>(app_handle: &AppHandle<R>, app: &App) -> tauri::Result<()> {
    let label = app_window_label(&app.id);

    if let Some(window) = app_handle.get_webview_window(&label) {
        let _ = window.unminimize();
        return window.set_focus();
    }

    // The host UI's hash router mounts the app from this fragment.
    let route = format!("index.html#/app?appId={}", app.id);

    WebviewWindowBuilder::new(app_handle, label, WebviewUrl::App(route.into()))
        .title(&app.name)
        .inner_size(APP_WINDOW_WIDTH, APP_WINDOW_HEIGHT)
        .min_inner_size(APP_WINDOW_MIN_WIDTH, APP_WINDOW_MIN_HEIGHT)
        .center()
        .build()?;

    Ok(())
}

/// Label of the window that hosts `app_id`.
fn app_window_label(app_id: &str) -> String {
    format!("{APP_WINDOW_LABEL_PREFIX}{app_id}")
}
