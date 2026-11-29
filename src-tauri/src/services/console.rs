//! Bounded, in-memory console output captured from app edit sessions.

use std::{
    collections::{HashMap, VecDeque},
    io,
    sync::{Arc, RwLock},
};

use rmcp::schemars;
use serde::{Deserialize, Serialize};

use crate::core::context::Context;
use crate::services::editor;

/// Most events retained for one app.
pub const MAX_EVENTS: usize = 2000;

/// Most characters retained in one message.
pub const MAX_MESSAGE_CHARS: usize = 8000;

/// Most console events one read returns by default.
const DEFAULT_READ_LIMIT: usize = 100;

/// Hard cap on console events per read.
const MAX_READ_LIMIT: usize = 2000;

/// Severity of a console event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ConsoleLevel {
    Debug,
    Info,
    Log,
    Warn,
    Error,
}

/// One console event reported by the host.
#[derive(Debug, Clone, Deserialize)]
pub struct ConsoleEventInput {
    pub level: ConsoleLevel,
    pub message: String,
    #[serde(default)]
    pub timestamp: u64,
}

/// One stored console event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ConsoleEvent {
    pub level: ConsoleLevel,
    pub message: String,
    /// Unix timestamp in milliseconds, when the app emitted the event.
    pub timestamp: u64,
}

/// Events returned by [`ConsoleStore::read`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ConsolePage {
    /// Latest events emitted after the requested timestamp.
    pub events: Vec<ConsoleEvent>,
    /// Oldest event timestamp in the buffer, if it holds any events.
    pub oldest_timestamp: Option<u64>,
    /// Newest event timestamp in the buffer, if it holds any events.
    pub newest_timestamp: Option<u64>,
}

/// Per-app console buffers shared by the command and MCP surfaces.
#[derive(Clone, Default)]
pub struct ConsoleStore {
    logs: Arc<RwLock<HashMap<String, VecDeque<ConsoleEvent>>>>,
}

impl ConsoleStore {
    /// Appends events, dropping the oldest when an app's buffer is full.
    pub fn append(&self, app_id: &str, inputs: Vec<ConsoleEventInput>) {
        if inputs.is_empty() {
            return;
        }

        let mut logs = self.logs.write().expect("console lock poisoned");
        let buffer = logs.entry(app_id.to_owned()).or_default();

        for input in inputs {
            if buffer.len() == MAX_EVENTS {
                buffer.pop_front();
            }

            buffer.push_back(ConsoleEvent {
                level: input.level,
                message: truncate(input.message),
                timestamp: input.timestamp,
            });
        }
    }

    /// Returns the latest `limit` events with a timestamp after `after`.
    pub fn read(&self, app_id: &str, after: u64, limit: usize) -> ConsolePage {
        let logs = self.logs.read().expect("console lock poisoned");
        let Some(buffer) = logs.get(app_id) else {
            return ConsolePage {
                events: Vec::new(),
                oldest_timestamp: None,
                newest_timestamp: None,
            };
        };

        let mut events = buffer
            .iter()
            .rev()
            .take_while(|event| event.timestamp > after)
            .take(limit)
            .cloned()
            .collect::<Vec<_>>();
        events.reverse();

        ConsolePage {
            events,
            oldest_timestamp: buffer.front().map(|event| event.timestamp),
            newest_timestamp: buffer.back().map(|event| event.timestamp),
        }
    }

    /// Drops an app's buffer.
    pub fn clear(&self, app_id: &str) {
        self.logs
            .write()
            .expect("console lock poisoned")
            .remove(app_id);
    }
}

/// Buffers console events from an app with an active edit session.
pub async fn report(ctx: &Context, app_id: &str, events: Vec<ConsoleEventInput>) {
    // Late events from a closed session must not recreate its buffer.
    if editor::get_session(ctx, app_id).await.is_err() {
        return;
    }

    ctx.console().append(app_id, events);
}

/// Reads console output from an app with an active edit session.
pub async fn read(
    ctx: &Context,
    app_id: &str,
    after: u64,
    limit: Option<usize>,
) -> io::Result<ConsolePage> {
    editor::get_session(ctx, app_id).await?;

    let limit = limit.unwrap_or(DEFAULT_READ_LIMIT).clamp(1, MAX_READ_LIMIT);

    Ok(ctx.console().read(app_id, after, limit))
}

/// Truncates a message to [`MAX_MESSAGE_CHARS`] characters.
fn truncate(message: String) -> String {
    if message.chars().count() <= MAX_MESSAGE_CHARS {
        return message;
    }

    let mut truncated = message.chars().take(MAX_MESSAGE_CHARS).collect::<String>();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(level: ConsoleLevel, message: &str, timestamp: u64) -> ConsoleEventInput {
        ConsoleEventInput {
            level,
            message: message.to_owned(),
            timestamp,
        }
    }

    #[test]
    fn reads_events_after_a_timestamp() {
        let store = ConsoleStore::default();
        store.append(
            "app",
            vec![
                event(ConsoleLevel::Log, "one", 100),
                event(ConsoleLevel::Warn, "two", 200),
                event(ConsoleLevel::Error, "three", 300),
            ],
        );

        let first = store.read("app", 0, 10);
        assert_eq!(
            first
                .events
                .iter()
                .map(|event| event.message.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "three"]
        );
        assert_eq!(first.oldest_timestamp, Some(100));
        assert_eq!(first.newest_timestamp, Some(300));

        let second = store.read("app", 150, 10);
        assert_eq!(
            second
                .events
                .iter()
                .map(|event| event.message.as_str())
                .collect::<Vec<_>>(),
            ["two", "three"]
        );

        let empty = store.read("app", 300, 10);
        assert!(empty.events.is_empty());
        assert_eq!(empty.oldest_timestamp, Some(100));
        assert_eq!(empty.newest_timestamp, Some(300));

        let unknown = store.read("unknown", 0, 10);
        assert!(unknown.events.is_empty());
        assert_eq!(unknown.oldest_timestamp, None);
        assert_eq!(unknown.newest_timestamp, None);
    }

    #[test]
    fn returns_the_latest_events_within_the_limit() {
        let store = ConsoleStore::default();
        store.append(
            "app",
            vec![
                event(ConsoleLevel::Log, "one", 100),
                event(ConsoleLevel::Log, "two", 200),
                event(ConsoleLevel::Log, "three", 300),
            ],
        );

        let page = store.read("app", 0, 2);
        assert_eq!(
            page.events
                .iter()
                .map(|event| event.message.as_str())
                .collect::<Vec<_>>(),
            ["two", "three"]
        );
    }

    #[test]
    fn caps_the_buffer_at_the_latest_events() {
        let store = ConsoleStore::default();
        let events = (0..MAX_EVENTS as u64 + 5)
            .map(|timestamp| event(ConsoleLevel::Log, &timestamp.to_string(), timestamp))
            .collect::<Vec<_>>();
        store.append("app", events);

        let page = store.read("app", 0, 10);
        assert_eq!(page.events.len(), 10);
        assert_eq!(page.events[0].timestamp, MAX_EVENTS as u64 - 5);
        assert_eq!(page.oldest_timestamp, Some(5));
        assert_eq!(page.newest_timestamp, Some(MAX_EVENTS as u64 + 4));

        let tail = store.read("app", MAX_EVENTS as u64 + 4, 10);
        assert!(tail.events.is_empty());
    }

    #[test]
    fn clears_one_app() {
        let store = ConsoleStore::default();
        store.append("app", vec![event(ConsoleLevel::Log, "one", 100)]);
        store.append("other", vec![event(ConsoleLevel::Log, "two", 100)]);

        store.clear("app");

        assert!(store.read("app", 0, 10).events.is_empty());
        assert_eq!(store.read("other", 0, 10).events.len(), 1);
    }

    #[test]
    fn truncates_long_messages() {
        let store = ConsoleStore::default();
        let message = "x".repeat(MAX_MESSAGE_CHARS + 10);
        store.append("app", vec![event(ConsoleLevel::Log, &message, 100)]);

        let page = store.read("app", 0, 1);
        assert_eq!(
            page.events[0].message.chars().count(),
            MAX_MESSAGE_CHARS + 1
        );
        assert!(page.events[0].message.ends_with('…'));
    }
}
