//! The REPL's raw traffic collector. The connection only invokes its callback; this module
//! owns the ordered history and its ordinary live widget.

use std::any::Any;
use std::sync::{Arc, Mutex};

use crossterm::event::KeyCode;
use fava_live::{Changes, Value as LiveValue};
use fava_primitives::RelayUrl;
use fava_relay::{Traffic, TransportConnection};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};
use serde_json::{Value as Json, json};

use crate::module::{Failure, Function, Receiver, TypeBinding};
use crate::value::{AppObject, Native, Value};
use crate::widget::{Pulse, Widget};

use super::params;

pub(super) struct ConnectionObject {
    pub(super) connection: Arc<dyn TransportConnection>,
    pub(super) relay: RelayUrl,
}

impl AppObject for ConnectionObject {
    fn type_name(&self) -> &'static str {
        "TransportConnection"
    }

    fn render(&self) -> Json {
        json!({ "relay": self.relay.to_string() })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Transcript {
    entries: Mutex<Vec<Json>>,
    revision: LiveValue<u64>,
}

impl Default for Transcript {
    fn default() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            revision: LiveValue::new(0),
        }
    }
}

impl Transcript {
    fn record(&self, relay: &RelayUrl, activity: Traffic<'_>) {
        let (direction, raw, error) = match activity {
            Traffic::Sending(raw) => ("sending", Some(raw), None),
            Traffic::Sent => ("sent", None, None),
            Traffic::SendFailed(error) => ("send_failed", None, Some(error.to_string())),
            Traffic::Received(raw) => ("received", Some(raw), None),
        };
        // Retain every callback before waking the view. Redraws may combine notifications;
        // the append-only history, not the wakeup, carries the observations.
        let mut entries = self.entries.lock().expect("REPL traffic poisoned");
        let sequence = entries.len() + 1;
        entries.push(json!({
            "sequence": sequence,
            "relay": relay.to_string(),
            "direction": direction,
            "raw": raw,
            "error": error,
        }));
        let notification = self
            .revision
            .set_notify_later(sequence as u64)
            .expect("traffic is open");
        drop(entries);
        notification.notify();
    }
}

struct Monitor {
    connection: Arc<dyn TransportConnection>,
    transcript: Arc<Transcript>,
    viewport: Mutex<Viewport>,
}

struct Viewport {
    start: usize,
    page: usize,
    max_start: usize,
    follow_tail: bool,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            start: 0,
            page: 1,
            max_start: 0,
            follow_tail: true,
        }
    }
}

struct TrafficWidget;

impl TrafficWidget {
    fn lines(monitor: &Monitor, width: u16) -> Vec<Line<'static>> {
        let entries = monitor
            .transcript
            .entries
            .lock()
            .expect("REPL traffic poisoned");
        let mut lines = Vec::new();
        for entry in entries.iter() {
            let (mark, colour) = match entry["direction"].as_str().expect("traffic direction") {
                "sending" => ("→", Color::Cyan),
                "received" => ("←", Color::Green),
                "sent" => ("✓", Color::DarkGray),
                _ => ("✕", Color::Red),
            };
            let prefix = format!(
                "{:04} {mark} {} ",
                entry["sequence"].as_u64().expect("traffic sequence"),
                entry["relay"].as_str().expect("traffic relay")
            );
            let raw = entry["raw"]
                .as_str()
                .or_else(|| entry["error"].as_str())
                .unwrap_or("write completed");
            for (index, part) in raw.split('\n').enumerate() {
                lines.push(Line::from(vec![
                    Span::styled(
                        if index == 0 {
                            prefix.clone()
                        } else {
                            String::new()
                        },
                        Style::new().fg(colour),
                    ),
                    Span::raw(part.to_owned()),
                ]));
            }
        }
        if lines.is_empty() {
            lines.push(Line::from("No traffic captured yet"));
        }
        crate::render::wrap(lines, width)
    }
}

impl Widget for TrafficWidget {
    type State = Monitor;

    fn state(value: &Value) -> Option<&Monitor> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref(),
            _ => None,
        }
    }

    fn chip(&self, monitor: &Monitor, _: Pulse) -> Vec<Span<'static>> {
        vec![Span::raw(format!(
            "⇅{}",
            monitor
                .transcript
                .entries
                .lock()
                .expect("REPL traffic poisoned")
                .len()
        ))]
    }

    fn height(&self, monitor: &Monitor, _: usize, width: u16) -> u16 {
        u16::try_from(Self::lines(monitor, width).len().saturating_add(2)).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        monitor: &Monitor,
        _: Pulse,
        _: usize,
        _: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let lines = Self::lines(monitor, area.width);
        let count = monitor
            .transcript
            .entries
            .lock()
            .expect("REPL traffic poisoned")
            .len();
        Paragraph::new(vec![
            Line::from(format!("Traffic log · {count} observations")),
            Line::from("PgUp/PgDn scroll · Home first · End follow latest"),
        ])
        .render(
            Rect::new(area.x, area.y, area.width, area.height.min(2)),
            buffer,
        );
        let page = usize::from(area.height.saturating_sub(2));
        let mut viewport = monitor.viewport.lock().expect("traffic viewport poisoned");
        viewport.page = page.max(1);
        viewport.max_start = lines.len().saturating_sub(page);
        viewport.start = if viewport.follow_tail {
            viewport.max_start
        } else {
            viewport.start.min(viewport.max_start)
        };
        Paragraph::new(
            lines
                .into_iter()
                .skip(viewport.start)
                .take(page)
                .collect::<Vec<_>>(),
        )
        .render(
            Rect::new(
                area.x,
                area.y.saturating_add(2),
                area.width,
                area.height.saturating_sub(2),
            ),
            buffer,
        );
    }

    fn key(&self, monitor: &Monitor, key: KeyCode) -> bool {
        if !matches!(
            key,
            KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End
        ) {
            return false;
        }
        let mut viewport = monitor.viewport.lock().expect("traffic viewport poisoned");
        match key {
            KeyCode::PageUp => {
                viewport.start = viewport.start.saturating_sub(viewport.page);
                viewport.follow_tail = false;
            }
            KeyCode::PageDown => {
                viewport.start = viewport
                    .start
                    .saturating_add(viewport.page)
                    .min(viewport.max_start);
                viewport.follow_tail = viewport.start == viewport.max_start;
            }
            KeyCode::Home => {
                viewport.start = 0;
                viewport.follow_tail = false;
            }
            KeyCode::End => {
                viewport.start = viewport.max_start;
                viewport.follow_tail = true;
            }
            _ => unreachable!(),
        }
        true
    }

    fn done(&self, _: &Monitor) -> bool {
        false
    }

    fn summary(&self, monitor: &Monitor) -> Vec<Span<'static>> {
        vec![Span::raw(format!(
            "{} traffic observations",
            monitor
                .transcript
                .entries
                .lock()
                .expect("REPL traffic poisoned")
                .len()
        ))]
    }

    fn changes(&self, monitor: &Monitor) -> Vec<Changes> {
        monitor.watch()
    }
}

impl AppObject for Monitor {
    fn type_name(&self) -> &'static str {
        "TrafficMonitor"
    }

    fn render(&self) -> Json {
        let entries = self
            .transcript
            .entries
            .lock()
            .expect("REPL traffic poisoned");
        json!({ "count": entries.len() })
    }

    fn field(&self, name: &str) -> Option<Value> {
        (name == "entries").then(|| {
            Value::from_json(json!(
                *self
                    .transcript
                    .entries
                    .lock()
                    .expect("REPL traffic poisoned")
            ))
        })
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.transcript.revision.live().changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(super) fn connection_binding() -> TypeBinding {
    TypeBinding::new(
        "TransportConnection",
        vec![Function::asynchronous(
            "on_traffic",
            Some(Receiver::Ref),
            params![],
            "pub async fn on_traffic(&self, callback: Option<TrafficCallback>) -> Result<(), TransportError>",
            "Installs the REPL's ordered raw-traffic collector on this existing connection; returns its history handle. The REPL supplies the Rust callback.",
            |call| async move {
                let connection = call.app::<ConnectionObject>()?;
                let target = Arc::clone(&connection.connection);
                let transcript = Arc::new(Transcript::default());
                let recorded = Arc::clone(&transcript);
                target
                    .on_traffic(Some(Arc::new(move |relay, activity| {
                        recorded.record(relay, activity);
                    })))
                    .await
                    .map_err(|error| Failure::call(&error))?;
                Ok(Value::Native(Native::App(Arc::new(Monitor {
                    connection: target,
                    transcript,
                    viewport: Mutex::new(Viewport::default()),
                }))))
            },
        )],
    )
}

pub(super) fn monitor_binding() -> TypeBinding {
    TypeBinding::new(
        "TrafficMonitor",
        vec![Function::asynchronous(
            "stop",
            Some(Receiver::Ref),
            params![],
            "pub async fn stop(&self) -> Result<(), TransportError>",
            "Removes this connection's current traffic callback and waits until it stops. The retained entries remain readable.",
            |call| async move {
                let monitor = call.app::<Monitor>()?;
                monitor
                    .connection
                    .on_traffic(None)
                    .await
                    .map_err(|error| Failure::call(&error))?;
                Ok(Value::Null)
            },
        )],
    ).with_widget(TrafficWidget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_relay::{BoxFuture, ClientMessage, TransportError};

    struct Connection;
    impl TransportConnection for Connection {
        fn write(&self, _: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            Box::pin(async { Ok(()) })
        }
        fn close(&self) {}
        fn on_traffic(
            &self,
            callback: Option<fava_relay::TrafficCallback>,
        ) -> BoxFuture<Result<(), TransportError>> {
            Box::pin(async move {
                if let Some(callback) = callback {
                    callback(
                        &RelayUrl::parse("ws://127.0.0.1:7777").unwrap(),
                        Traffic::Received("widget-only-observation"),
                    );
                }
                Ok(())
            })
        }
    }

    fn monitor() -> Monitor {
        Monitor {
            connection: Arc::new(Connection),
            transcript: Arc::new(Transcript::default()),
            viewport: Mutex::new(Viewport::default()),
        }
    }

    fn draw(monitor: &Monitor, width: u16, height: u16) -> Vec<String> {
        let area = Rect::new(0, 0, width, height);
        let mut buffer = Buffer::empty(area);
        TrafficWidget.draw(
            monitor,
            Pulse::new(std::time::Duration::ZERO),
            0,
            None,
            area,
            &mut buffer,
        );
        buffer
            .content
            .chunks(usize::from(width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect())
            .collect()
    }

    #[test]
    fn raw_callbacks_retain_unknown_malformed_repeated_and_multiline_text() {
        let transcript = Transcript::default();
        let relay = RelayUrl::parse("ws://127.0.0.1:7777").unwrap();
        let raw = "  [\"UNKNOWN\",\n {\"untouched\": true}]  ";
        for activity in [
            Traffic::Sending("[\"REQ\",\"one\",{}]"),
            Traffic::Received("this is not JSON"),
            Traffic::Received(raw),
            Traffic::Received(raw),
            Traffic::Sent,
        ] {
            transcript.record(&relay, activity);
        }
        let entries = transcript.entries.lock().unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[1]["raw"], "this is not JSON");
        assert_eq!(entries[2]["raw"], raw);
        assert_eq!(entries[3]["raw"], raw);
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry["sequence"], index + 1);
            assert_eq!(entry["relay"], relay.to_string());
        }
    }

    #[tokio::test]
    async fn binding_registers_a_widget_without_printing_callback_traffic() {
        let bindings = crate::engine::Bindings::default();
        bindings.bind(
            "connection",
            Value::Native(Native::App(Arc::new(ConnectionObject {
                connection: Arc::new(Connection),
                relay: RelayUrl::parse("ws://127.0.0.1:7777").unwrap(),
            }))),
        );
        let outcome = crate::app::tests::play_init::<crate::bindings::Repl>(
            None,
            bindings,
            true,
            &[
                "$traffic = $connection.on_traffic()",
                "assert_eq!($traffic.count, 1)",
                "assert_eq!($traffic.entries.count, 1)",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(
            outcome.out, "1\n1\n",
            "the binding displays its widget; callbacks never print to the console"
        );
    }

    #[tokio::test]
    async fn coalesced_wakes_keep_every_observation_in_order() {
        let monitor = monitor();
        let relay = RelayUrl::parse("ws://127.0.0.1:7777").unwrap();
        let mut changes = monitor.watch().remove(0);
        for number in 0..100 {
            monitor
                .transcript
                .record(&relay, Traffic::Received(&format!("message {number}")));
        }
        changes.changed().await.unwrap();
        let entries = monitor.transcript.entries.lock().unwrap();
        assert_eq!(entries.len(), 100);
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry["sequence"], index + 1);
            assert_eq!(entry["raw"], format!("message {index}"));
        }
    }

    #[test]
    fn every_wrapped_line_of_one_large_message_is_accessible_by_paging() {
        let monitor = monitor();
        let relay = RelayUrl::parse("ws://127.0.0.1:7777").unwrap();
        let raw = format!("LONG-BEGIN {} LONG-END", "0123456789".repeat(100));
        monitor.transcript.record(&relay, Traffic::Received(&raw));
        let all: Vec<_> = TrafficWidget::lines(&monitor, 24)
            .iter()
            .map(Line::to_string)
            .collect();
        assert!(all.len() > 12);
        assert!(all.join("").contains(&raw));
        assert!(draw(&monitor, 24, 6).join("").contains("LONG-END"));
        assert!(TrafficWidget.key(&monitor, KeyCode::Home));
        let mut seen = std::collections::BTreeSet::new();
        loop {
            let shown = draw(&monitor, 24, 6);
            let viewport = monitor.viewport.lock().unwrap();
            for index in 0..viewport.page.min(all.len() - viewport.start) {
                assert_eq!(
                    shown[index + 2].trim_end(),
                    all[viewport.start + index].trim_end()
                );
                seen.insert(viewport.start + index);
            }
            let at_end = viewport.start == viewport.max_start;
            drop(viewport);
            if at_end {
                break;
            }
            assert!(TrafficWidget.key(&monitor, KeyCode::PageDown));
        }
        assert_eq!(seen.len(), all.len());
        TrafficWidget.key(&monitor, KeyCode::Home);
        let first = draw(&monitor, 24, 6);
        monitor
            .transcript
            .record(&relay, Traffic::Received("new arrival"));
        assert_eq!(
            draw(&monitor, 24, 6)[2..],
            first[2..],
            "paging back stays pinned while traffic arrives"
        );
        TrafficWidget.key(&monitor, KeyCode::End);
        assert!(draw(&monitor, 24, 6).join("").contains("new arrival"));
        assert!(!TrafficWidget.key(&monitor, KeyCode::Char('x')));
    }
}
