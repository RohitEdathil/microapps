//! Refresh requests sent from the backend to the host UI.
//!
//! MCP tools call [`UiController`] after changing data, so every open window
//! can refresh without polling. Tauri commands are initiated by the host UI,
//! which already refreshes itself.

use log::warn;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime};

/// Sink that delivers an event to every open window.
type EventEmitter = Box<dyn Fn(UiControlEvent) + Send + Sync>;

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
    /// App the event applies to, set for every event except
    /// [`UiControlEventType::RefreshListPage`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
}

/// Emits refresh requests to the host UI.
pub struct UiController {
    emit: EventEmitter,
}

impl UiController {
    /// Creates a controller that broadcasts events through the supplied app
    /// handle.
    pub fn new<R: Runtime>(app: AppHandle<R>) -> Self {
        Self {
            emit: Box::new(move |event| {
                if let Err(error) = app.emit(UI_CONTROL_EVENT, event) {
                    warn!("failed to emit UI control event: {error}");
                }
            }),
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
        let event = UiControlEvent {
            event_type,
            payload: UiControlPayload { app_id },
        };

        (self.emit)(event);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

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
