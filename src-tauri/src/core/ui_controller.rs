//! Refresh requests sent from the backend to the host UI.

use std::sync::Arc;

use log::warn;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime};

/// Sink that delivers an event to every open window.
type EventEmitter = Arc<dyn Fn(UiControlEvent) + Send + Sync>;

/// Event emitted to the host UI when something needs to be refreshed.
pub const UI_CONTROL_EVENT: &str = "microapps:ui-control";

/// Shape of every UI control event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiControlEvent {
    #[serde(rename = "type")]
    pub event_type: UiControlEventType,
    pub payload: UiControlPayload,
}

/// Action the host UI should perform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UiControlEventType {
    /// Reload the app list.
    RefreshListPage,
    /// Reload one app and its page.
    RefreshApp,
    /// Reload the editing window for one app.
    RefreshSession,
    /// Report that an edit session was saved.
    SessionSaved,
}

/// Data attached to a UI control event.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiControlPayload {
    /// App an event applies to; unset for [`UiControlEventType::RefreshListPage`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
}

/// Emits refresh requests; the default controller is a no-op.
#[derive(Clone, Default)]
pub struct UiController {
    emit: Option<EventEmitter>,
}

impl UiController {
    /// Creates a controller that emits through `app`.
    pub fn new<R: Runtime>(app: AppHandle<R>) -> Self {
        Self {
            emit: Some(Arc::new(move |event| {
                if let Err(error) = app.emit(UI_CONTROL_EVENT, event) {
                    warn!("failed to emit UI control event: {error}");
                }
            })),
        }
    }

    /// Asks every open window to reload the app list.
    pub fn refresh_list_page(&self) {
        self.send(UiControlEventType::RefreshListPage, None);
    }

    /// Asks every open window to reload one app and its page.
    pub fn refresh_app(&self, app_id: &str) {
        self.send(UiControlEventType::RefreshApp, Some(app_id.to_owned()));
    }

    /// Asks every open window to reload one app's edit session.
    pub fn refresh_session(&self, app_id: &str) {
        self.send(UiControlEventType::RefreshSession, Some(app_id.to_owned()));
    }

    /// Tells open windows that an edit session was saved.
    pub fn session_saved(&self, app_id: &str) {
        self.send(UiControlEventType::SessionSaved, Some(app_id.to_owned()));
    }

    fn send(&self, event_type: UiControlEventType, app_id: Option<String>) {
        let Some(emit) = &self.emit else {
            return;
        };

        emit(UiControlEvent {
            event_type,
            payload: UiControlPayload { app_id },
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn refresh_without_a_sink_is_a_no_op() {
        UiController::default().refresh_list_page();
    }

    #[test]
    fn serializes_the_event_shape() {
        assert_eq!(
            serde_json::to_value(UiControlEvent {
                event_type: UiControlEventType::RefreshListPage,
                payload: UiControlPayload::default(),
            })
            .expect("serialize refreshListPage"),
            json!({ "type": "refreshListPage", "payload": {} })
        );

        assert_eq!(
            serde_json::to_value(UiControlEvent {
                event_type: UiControlEventType::RefreshApp,
                payload: UiControlPayload {
                    app_id: Some("microapp:example".to_owned()),
                },
            })
            .expect("serialize refreshApp"),
            json!({ "type": "refreshApp", "payload": { "appId": "microapp:example" } })
        );

        assert_eq!(
            serde_json::to_value(UiControlEvent {
                event_type: UiControlEventType::RefreshSession,
                payload: UiControlPayload {
                    app_id: Some("microapp:example".to_owned()),
                },
            })
            .expect("serialize refreshSession"),
            json!({ "type": "refreshSession", "payload": { "appId": "microapp:example" } })
        );

        assert_eq!(
            serde_json::to_value(UiControlEvent {
                event_type: UiControlEventType::SessionSaved,
                payload: UiControlPayload {
                    app_id: Some("microapp:example".to_owned()),
                },
            })
            .expect("serialize sessionSaved"),
            json!({ "type": "sessionSaved", "payload": { "appId": "microapp:example" } })
        );
    }
}
