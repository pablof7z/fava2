//! The REPL's `TrafficLog`: `TrafficLog::new($relay)` installs a raw traffic callback on the
//! relay's connection and on each later connection of the same relay. The connection only
//! invokes its callback; this module owns the ordered history and its ordinary live widget.
//!
//! The history keeps the exact text. The card parses each frame itself, for display only:
//! received frames with `fava_relay::decode`, sent frames (REQ, CLOSE, EVENT, AUTH) as the JSON
//! arrays they are. A frame that does not parse is shown raw.

use std::any::Any;
use std::sync::{Arc, Mutex};

use crossterm::event::KeyCode;
use fava_live::{Changes, Value as LiveValue};
use fava_primitives::{Event, RelayUrl};
use fava_relay::{Relay, RelayMessage, Traffic, TransportConnection, decode};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};
use serde_json::{Value as Json, json};
use unicode_width::UnicodeWidthStr;

use crate::module::{Failure, Function, Receiver, TypeBinding};
use crate::value::{AppObject, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

use super::params;

/// How many frames one page of the expanded card shows. The card is this many rows plus its
/// two header rows tall, whatever the count.
const PAGE: u16 = 12;
const SELECTED: Color = Color::Indexed(240);

/// One frame as the card shows it: `prefix` is `0004 ←`, `body` the parsed command. The relay
/// is the same for every frame, so it is drawn once, in the header.
struct Label {
    prefix: String,
    body: String,
}

struct Transcript {
    /// The relay host the log follows, shown once in the card header.
    host: String,
    entries: Mutex<Vec<Json>>,
    /// One label per entry, pushed with it (lock `entries` first).
    labels: Mutex<Vec<Label>>,
    revision: LiveValue<u64>,
}

impl Transcript {
    fn new(relay: &RelayUrl) -> Self {
        let url = relay.to_string();
        let host = url
            .split_once("://")
            .map_or(url.as_str(), |(_, rest)| rest)
            .trim_end_matches('/')
            .to_owned();
        Self {
            host,
            entries: Mutex::new(Vec::new()),
            labels: Mutex::new(Vec::new()),
            revision: LiveValue::new(0),
        }
    }
}

impl Transcript {
    fn record(&self, activity: Traffic<'_>) {
        let (direction, raw, error) = match activity {
            Traffic::Sending(raw) => ("sending", Some(raw), None),
            Traffic::Sent => return,
            Traffic::SendFailed(error) => ("send_failed", None, Some(error.to_string())),
            Traffic::Received(raw) => ("received", Some(raw), None),
        };
        // Retain message attempts, received text and failures before notifying.
        // Redraws may combine notifications; the history preserves their order.
        let mut entries = self.entries.lock().expect("REPL traffic poisoned");
        let sequence = entries.len() + 1;
        let label = label(sequence, direction, raw, error.as_deref());
        entries.push(json!({
            "sequence": sequence,
            "direction": direction,
            "raw": raw,
            "error": error,
        }));
        self.labels
            .lock()
            .expect("REPL traffic poisoned")
            .push(label);
        let notification = self
            .revision
            .set_notify_later(sequence as u64)
            .expect("traffic is open");
        drop(entries);
        notification.notify();
    }
}

/// The first eight characters of an id, enough to tell frames apart.
fn short(id: impl ToString) -> String {
    id.to_string().chars().take(8).collect()
}

/// One line of text: control characters (newlines, tabs) become spaces.
fn flat(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn event_body(event: &Event) -> String {
    format!(
        "EVENT kind:{} {} \"{}\"",
        event.kind,
        short(event.id),
        flat(&event.content)
    )
}

/// The parsed command of a frame the relay sent us, or `None` when it does not parse.
fn received_body(raw: &str) -> Option<String> {
    Some(match decode(raw).ok()?? {
        RelayMessage::Event {
            subscription_id,
            event,
        } => format!("{subscription_id} {}", event_body(&event)),
        RelayMessage::Eose { subscription_id } => format!("{subscription_id} EOSE"),
        RelayMessage::Closed {
            subscription_id,
            message,
        } => format!("{subscription_id} CLOSED {}", flat(&message)),
        RelayMessage::Ok {
            event_id,
            accepted,
            message,
        } => format!("OK {} {accepted} {}", short(event_id), flat(&message)),
        RelayMessage::Notice { message } => format!("NOTICE {}", flat(&message)),
        RelayMessage::Auth { challenge } => format!("AUTH {}", flat(&challenge)),
    })
}

/// The parsed command of a frame we sent (a client message), or `None` when it does not parse.
fn sent_body(raw: &str) -> Option<String> {
    let Json::Array(parts) = serde_json::from_str(raw).ok()? else {
        return None;
    };
    let word = parts.first()?.as_str()?;
    Some(match word {
        "REQ" => {
            let filters: Vec<String> = parts.get(2..)?.iter().map(Json::to_string).collect();
            format!("REQ {} {}", parts.get(1)?.as_str()?, filters.join(" "))
                .trim_end()
                .to_owned()
        }
        "CLOSE" => format!("CLOSE {}", parts.get(1)?.as_str()?),
        "EVENT" => event_body(&serde_json::from_value(parts.get(1)?.clone()).ok()?),
        "AUTH" => {
            let event: Event = serde_json::from_value(parts.get(1)?.clone()).ok()?;
            format!(
                "AUTH kind:{} {} {}",
                event.kind,
                short(event.id),
                short(event.pubkey)
            )
        }
        _ => return None,
    })
}

fn label(sequence: usize, direction: &str, raw: Option<&str>, error: Option<&str>) -> Label {
    let mark = match direction {
        "sending" => "→",
        "received" => "←",
        _ => "✕",
    };
    let body = match (direction, raw) {
        ("received", Some(raw)) => received_body(raw),
        ("sending", Some(raw)) => sent_body(raw),
        _ => None,
    }
    .unwrap_or_else(|| {
        raw.map(flat)
            .or_else(|| error.map(|error| format!("send failed: {}", flat(error))))
            .unwrap_or_default()
    });
    Label {
        prefix: format!("{sequence:04} {mark}"),
        body,
    }
}

struct Monitor {
    capture: Capture,
    viewport: Mutex<Viewport>,
}

/// Which frames are on screen. `visible` holds the positions in `entries` of the rows drawn
/// last, which is what the selectable rows refer to.
struct Viewport {
    top: usize,
    page: usize,
    max_top: usize,
    follow_tail: bool,
    query: String,
    editing: bool,
    visible: Vec<usize>,
    /// The positions matching `query`, for the query and entry count they were computed for.
    matched: Option<(String, usize, Vec<usize>)>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            top: 0,
            page: usize::from(PAGE),
            max_top: 0,
            follow_tail: true,
            query: String::new(),
            editing: false,
            visible: Vec::new(),
            matched: None,
        }
    }
}

/// The positions of the frames whose row text or raw text fuzzy-matches `query`, in order.
fn search(query: &str, labels: &[Label], entries: &[Json]) -> Vec<usize> {
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buffer = Vec::new();
    let mut score = |text: &str| {
        pattern
            .score(Utf32Str::new(text, &mut buffer), &mut matcher)
            .is_some()
    };
    (0..labels.len())
        .filter(|&at| {
            let label = &labels[at];
            let raw = entries[at]["raw"]
                .as_str()
                .or_else(|| entries[at]["error"].as_str())
                .unwrap_or_default();
            score(&format!("{} {}", label.prefix, label.body)) || score(raw)
        })
        .collect()
}

/// `text` cut to `width` columns, with `…` where it was cut.
fn truncate(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for character in text.chars() {
        let step = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if used + step + 1 > width {
            break;
        }
        out.push(character);
        used += step;
    }
    out.push('…');
    out
}

struct TrafficWidget;

impl TrafficWidget {
    fn header(
        host: &str,
        viewport: &Viewport,
        total: usize,
        matched: usize,
        first: usize,
        shown: usize,
    ) -> String {
        let mut text = format!("Traffic log · {host} · {total} frames");
        if viewport.editing || !viewport.query.is_empty() {
            text.push_str(&format!(
                " · /{}{} {matched} match{}",
                viewport.query,
                if viewport.editing { "▌" } else { "" },
                if matched == 1 { "" } else { "es" }
            ));
        }
        if shown > 0 {
            let page = viewport.page.max(1);
            text.push_str(&format!(
                " · {}–{} of {matched} · page {}/{}",
                first + 1,
                first + shown,
                (first + shown).div_ceil(page),
                matched.div_ceil(page)
            ));
        }
        text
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
                .capture
                .transcript
                .entries
                .lock()
                .expect("REPL traffic poisoned")
                .len()
        ))]
    }

    /// Constant: two header rows and one page of frames, whatever the count.
    fn height(&self, _: &Monitor, _: usize, _: u16) -> u16 {
        PAGE + 2
    }

    fn draw(
        &self,
        monitor: &Monitor,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let entries = monitor
            .capture
            .transcript
            .entries
            .lock()
            .expect("REPL traffic poisoned");
        let labels = monitor
            .capture
            .transcript
            .labels
            .lock()
            .expect("REPL traffic poisoned");
        let mut viewport = monitor.viewport.lock().expect("traffic viewport poisoned");
        let width = usize::from(area.width);
        let page = usize::from(area.height.saturating_sub(2)).max(1);
        viewport.page = page;
        let current = viewport
            .matched
            .as_ref()
            .is_some_and(|(query, count, _)| *query == viewport.query && *count == entries.len());
        if !current {
            let positions = if viewport.query.trim().is_empty() {
                (0..entries.len()).collect()
            } else {
                search(&viewport.query, &labels, &entries)
            };
            viewport.matched = Some((viewport.query.clone(), entries.len(), positions));
        }
        let matched = viewport.matched.as_ref().expect("matches computed").2.len();
        viewport.max_top = matched.saturating_sub(page);
        viewport.top = if viewport.follow_tail {
            viewport.max_top
        } else {
            viewport.top.min(viewport.max_top)
        };
        let first = viewport.top;
        let shown: Vec<usize> = viewport.matched.as_ref().expect("matches computed").2
            [first..(first + page).min(matched)]
            .to_vec();
        viewport.visible = shown.clone();

        let hint = if viewport.editing {
            "type to filter · ⏎ keep filter · Esc clear"
        } else {
            "↑↓ select · ⏎ show frame · PgUp/PgDn page · Home first · End latest · / search · Esc clear"
        };
        let mut lines = vec![
            Line::from(truncate(
                &Self::header(
                    &monitor.capture.transcript.host,
                    &viewport,
                    entries.len(),
                    matched,
                    first,
                    shown.len(),
                ),
                width,
            )),
            Line::from(truncate(hint, width)),
        ];
        for (index, &at) in shown.iter().enumerate() {
            let label = &labels[at];
            let colour = match entries[at]["direction"]
                .as_str()
                .expect("traffic direction")
            {
                "sending" => Color::Cyan,
                "received" => Color::Green,
                _ => Color::Red,
            };
            let prefix = truncate(&label.prefix, width);
            let body = truncate(
                &format!(" {}", label.body),
                width.saturating_sub(prefix.width()),
            );
            let mut line = Line::from(vec![
                Span::styled(prefix, Style::new().fg(colour)),
                Span::raw(body),
            ]);
            if focus == Some(index) {
                line = line.style(Style::new().bg(SELECTED));
            }
            lines.push(line);
        }
        if shown.is_empty() {
            lines.push(Line::from(if entries.is_empty() {
                "No traffic captured yet"
            } else {
                "No frame matches"
            }));
        }
        Paragraph::new(lines).render(area, buffer);
    }

    /// One row per frame on screen; `⏎` prints that frame's exact text.
    fn rows(&self, monitor: &Monitor, variable: &str) -> Vec<Row> {
        let entries = monitor
            .capture
            .transcript
            .entries
            .lock()
            .expect("REPL traffic poisoned");
        let viewport = monitor.viewport.lock().expect("traffic viewport poisoned");
        viewport
            .visible
            .iter()
            .filter_map(|&at| entries.get(at))
            .map(|entry| {
                let field = if entry["raw"].is_null() {
                    "error"
                } else {
                    "raw"
                };
                let shown = entry[field].is_string();
                Row {
                    actions: if shown {
                        vec![Action::new(
                            'f',
                            "frame",
                            format!(
                                "{variable}.entries.{}.{field}",
                                entry["sequence"].as_u64().expect("traffic sequence") - 1
                            ),
                        )]
                    } else {
                        Vec::new()
                    },
                }
            })
            .collect()
    }

    fn key(&self, monitor: &Monitor, key: KeyCode) -> bool {
        let mut viewport = monitor.viewport.lock().expect("traffic viewport poisoned");
        match key {
            KeyCode::PageUp => {
                viewport.top = viewport.top.saturating_sub(viewport.page);
                viewport.follow_tail = false;
            }
            KeyCode::PageDown => {
                viewport.top = viewport
                    .top
                    .saturating_add(viewport.page)
                    .min(viewport.max_top);
                viewport.follow_tail = viewport.top == viewport.max_top;
            }
            KeyCode::Home => {
                viewport.top = 0;
                viewport.follow_tail = false;
            }
            KeyCode::End => {
                viewport.top = viewport.max_top;
                viewport.follow_tail = true;
            }
            KeyCode::Esc if viewport.editing || !viewport.query.is_empty() => {
                viewport.query.clear();
                viewport.editing = false;
                viewport.follow_tail = true;
            }
            KeyCode::Char('/') if !viewport.editing => viewport.editing = true,
            KeyCode::Char(character) if viewport.editing => {
                viewport.query.push(character);
                viewport.follow_tail = true;
            }
            KeyCode::Backspace if viewport.editing => {
                viewport.query.pop();
                viewport.follow_tail = true;
            }
            KeyCode::Enter if viewport.editing => viewport.editing = false,
            _ => return false,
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
                .capture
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
        "TrafficLog"
    }

    fn render(&self) -> Json {
        let entries = self
            .capture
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
                    .capture
                    .transcript
                    .entries
                    .lock()
                    .expect("REPL traffic poisoned")
            ))
        })
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.capture.transcript.revision.live().changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Follows one relay: the callback is installed on its current connection and on each later one.
struct Capture {
    transcript: Arc<Transcript>,
    /// The connection the callback is installed on.
    installed: Arc<Mutex<Option<Arc<dyn TransportConnection>>>>,
    follower: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Capture {
    /// Installs on the relay's current connection, then on every connection that follows.
    async fn start(relay: Relay, transcript: Arc<Transcript>) -> Self {
        let installed: Arc<Mutex<Option<Arc<dyn TransportConnection>>>> = Arc::default();
        let mut changes = relay.connection().changes();
        install(&relay, &transcript, &installed).await;
        let follower = tokio::spawn({
            let (transcript, installed) = (Arc::clone(&transcript), Arc::clone(&installed));
            async move {
                while changes.changed().await.is_ok() {
                    install(&relay, &transcript, &installed).await;
                }
            }
        });
        Self {
            transcript,
            installed,
            follower: Mutex::new(Some(follower)),
        }
    }

    fn unfollow(&self) {
        if let Some(follower) = self
            .follower
            .lock()
            .expect("traffic follower poisoned")
            .take()
        {
            follower.abort();
        }
    }

    async fn stop(&self) {
        self.unfollow();
        let connection = self
            .installed
            .lock()
            .expect("traffic capture poisoned")
            .take();
        if let Some(connection) = connection {
            let _ = connection.on_traffic(None).await;
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.unfollow();
    }
}

async fn install(
    relay: &Relay,
    transcript: &Arc<Transcript>,
    installed: &Mutex<Option<Arc<dyn TransportConnection>>>,
) {
    let Some(connection) = relay.transport() else {
        return;
    };
    {
        let mut installed = installed.lock().expect("traffic capture poisoned");
        if installed
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &connection))
        {
            return;
        }
        *installed = Some(Arc::clone(&connection));
    }
    let recorded = Arc::clone(transcript);
    let _ = connection
        .on_traffic(Some(Arc::new(move |_, activity| {
            recorded.record(activity);
        })))
        .await;
}

pub(super) fn monitor_binding() -> TypeBinding {
    TypeBinding::new(
        "TrafficLog",
        vec![
            Function::asynchronous(
                "new",
                None,
                params![("relay", "&Relay")],
                "pub async fn new(relay: &Relay) -> TrafficLog",
                "Captures outgoing message attempts, received text and send failures across this relay's connections. Successful local write notifications are omitted. A relay that connects after this call loses the frames written before the callback is installed.",
                |call| async move {
                    let relay = match call.arg(0) {
                        Value::Native(Native::Relay(relay)) => relay.clone(),
                        _ => {
                            return Err(Failure::repl(
                                "argument `relay: &Relay`: expected a Relay",
                            ));
                        }
                    };
                    let capture = Capture::start(relay.clone(), Arc::new(Transcript::new(relay.url()))).await;
                    Ok(Value::Native(Native::App(Arc::new(Monitor {
                        capture,
                        viewport: Mutex::new(Viewport::default()),
                    }))))
                },
            ),
            Function::asynchronous(
                "stop",
                Some(Receiver::Ref),
                params![],
                "pub async fn stop(&self)",
                "Removes the callback from the relay's connection and stops following reconnects. The retained entries remain readable.",
                |call| async move {
                    call.app::<Monitor>()?.capture.stop().await;
                    Ok(Value::Null)
                },
            ),
        ],
    )
    .with_widget(TrafficWidget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    fn url() -> RelayUrl {
        RelayUrl::parse("ws://127.0.0.1:7777").unwrap()
    }

    /// A relay over a mock transport that answers nothing by itself.
    fn relay(transport: &MockTransport) -> Relay {
        transport.relay(&url()).silent(true);
        Relay::builder(
            url(),
            Arc::new(transport.clone()),
            fava_event_model::EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            },
        )
        .build()
    }

    async fn until(mut done: impl FnMut() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("condition not reached");
    }

    fn monitor() -> Monitor {
        Monitor {
            capture: Capture {
                transcript: Arc::new(Transcript::new(&url())),
                installed: Arc::default(),
                follower: Mutex::new(None),
            },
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
        let relay = RelayUrl::parse("ws://127.0.0.1:7777").unwrap();
        let transcript = Transcript::new(&relay);
        let raw = "  [\"UNKNOWN\",\n {\"untouched\": true}]  ";
        for activity in [
            Traffic::Sending("[\"REQ\",\"one\",{}]"),
            Traffic::Received("this is not JSON"),
            Traffic::Received(raw),
            Traffic::Received(raw),
            Traffic::Sent,
        ] {
            transcript.record(activity);
        }
        let revision = transcript.revision.live().revision();
        transcript.record(Traffic::Sent);
        assert_eq!(transcript.revision.live().revision(), revision);
        let entries = transcript.entries.lock().unwrap();
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[1]["raw"], "this is not JSON");
        assert_eq!(entries[2]["raw"], raw);
        assert_eq!(entries[3]["raw"], raw);
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry["sequence"], index + 1);
        }
    }

    #[tokio::test]
    async fn traffic_log_new_takes_a_relay_and_prints_no_callback_traffic() {
        let transport = MockTransport::new();
        let relay = relay(&transport);
        // Demand keeps the relay connecting again after each session.
        let _req = relay.request(Vec::new(), fava_relay::ReqOptions::default());
        until(|| relay.transport().is_some()).await;

        let bindings = crate::engine::Bindings::default();
        bindings.bind("relay", Value::Native(Native::Relay(relay.clone())));
        let outcome = crate::app::tests::play_init::<crate::bindings::Repl>(
            None,
            bindings,
            true,
            &[
                "$traffic = TrafficLog::new($relay)",
                "assert_eq!($traffic.count, 0)",
            ],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.out, "0\n", "callbacks never print to the console");
    }

    /// The entries that are `EVENT` frames the relay sent, as (sequence, raw text).
    fn event_frames(capture: &Capture) -> Vec<(u64, String)> {
        capture
            .transcript
            .entries
            .lock()
            .unwrap()
            .iter()
            .filter_map(|entry| {
                let raw = entry["raw"].as_str()?;
                raw.starts_with("[\"EVENT\",")
                    .then(|| (entry["sequence"].as_u64().unwrap(), raw.to_owned()))
            })
            .collect()
    }

    #[tokio::test]
    async fn capture_installs_on_each_new_connection_and_stop_removes_it() {
        let transport = MockTransport::new();
        let mock = transport.relay(&url());
        let relay = relay(&transport);
        let _req = relay.request(
            vec![fava_primitives::FilterSnapshot::new().kind(fava_primitives::KIND_TEXT_NOTE)],
            fava_relay::ReqOptions::default(),
        );
        until(|| relay.transport().is_some()).await;
        let capture = Capture::start(relay.clone(), Arc::new(Transcript::new(&url()))).await;
        let account = TestAccount::new("traffic");
        let (one, two, three) = (
            account.note("one", 1).await,
            account.note("two", 2).await,
            account.note("three", 3).await,
        );
        until(|| transport.reqs().len() == 1).await;
        mock.push(one.clone()).await;
        until(|| event_frames(&capture).len() == 1).await;

        // End the session: the relay reconnects, which is a new connection.
        mock.disconnect();
        until(|| mock.connects() == 2 && transport.reqs().len() == 2).await;
        // Wait until the callback sits on the new connection.
        until(|| {
            let installed = capture.installed.lock().unwrap().clone();
            match (installed, relay.transport()) {
                (Some(installed), Some(current)) => {
                    std::ptr::addr_eq(Arc::as_ptr(&installed), Arc::as_ptr(&current))
                }
                _ => false,
            }
        })
        .await;
        mock.push(two.clone()).await;
        until(|| event_frames(&capture).len() == 2).await;
        let frames = event_frames(&capture);
        assert!(frames[0].1.contains(&one.id.to_string()));
        assert!(frames[1].1.contains(&two.id.to_string()));
        assert!(frames[1].0 > frames[0].0, "one history across connections");

        capture.stop().await;
        mock.push(three).await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(event_frames(&capture).len(), 2, "stop removed the callback");
    }

    #[tokio::test]
    async fn coalesced_wakes_keep_every_observation_in_order() {
        let monitor = monitor();
        let mut changes = monitor.watch().remove(0);
        for number in 0..100 {
            monitor
                .capture
                .transcript
                .record(Traffic::Received(&format!("message {number}")));
        }
        changes.changed().await.unwrap();
        let entries = monitor.capture.transcript.entries.lock().unwrap();
        assert_eq!(entries.len(), 100);
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry["sequence"], index + 1);
            assert_eq!(entry["raw"], format!("message {index}"));
        }
    }

    fn record_many(monitor: &Monitor, count: usize) {
        for number in 0..count {
            monitor
                .capture
                .transcript
                .record(Traffic::Received(&format!("message {number}")));
        }
    }

    #[test]
    fn frames_are_parsed_for_display_and_unparsable_ones_show_raw() {
        let body = |direction: &str, raw: &str| label(1, direction, Some(raw), None).body;
        assert_eq!(
            body("sending", r#"["REQ","fava-2",{"kinds":[1]}]"#),
            r#"REQ fava-2 {"kinds":[1]}"#
        );
        assert_eq!(body("sending", r#"["CLOSE","fava-2"]"#), "CLOSE fava-2");
        assert_eq!(body("received", r#"["EOSE","fava-2"]"#), "fava-2 EOSE");
        assert_eq!(
            body("received", r#"["NOTICE","slow\ndown"]"#),
            "NOTICE slow down"
        );
        assert_eq!(
            body("received", r#"["CLOSED","fava-2","blocked"]"#),
            "fava-2 CLOSED blocked"
        );
        assert_eq!(
            body(
                "received",
                r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",false,"no"]"#
            ),
            "OK 00000000 false no"
        );
        assert_eq!(body("received", "this is not JSON"), "this is not JSON");
        assert_eq!(
            body("received", r#"["AUTH","challenge\n1"]"#),
            "AUTH challenge 1"
        );
        assert_eq!(body("received", r#"["UNKNOWN","x"]"#), r#"["UNKNOWN","x"]"#);
        assert_eq!(body("sending", r#"["REQ"]"#), r#"["REQ"]"#);
        assert_eq!(body("sending", r#"["AUTH"]"#), r#"["AUTH"]"#);
        assert_eq!(
            body("sending", r#"["AUTH","not-an-event"]"#),
            r#"["AUTH","not-an-event"]"#
        );
        let row = label(4, "received", Some(r#"["EOSE","fava-2"]"#), None);
        assert_eq!(row.prefix, "0004 ←");
        let shown = {
            let monitor = monitor();
            record_many(&monitor, 1);
            draw(&monitor, 70, PAGE + 2)
        };
        assert!(
            shown[0].contains("Traffic log · 127.0.0.1:7777 · 1 frames"),
            "{}",
            shown[0]
        );
        assert!(!shown[2].contains("127.0.0.1"), "{}", shown[2]);
    }

    #[tokio::test]
    async fn event_frames_show_kind_short_id_and_content() {
        let event = TestAccount::new("traffic").note("hello\nworld", 1).await;
        let raw = serde_json::to_string(&json!(["EVENT", "fava-2", event])).unwrap();
        let row = label(7, "received", Some(&raw), None);
        assert_eq!(row.prefix, "0007 ←");
        assert_eq!(
            row.body,
            format!(
                "fava-2 EVENT kind:1 {} \"hello world\"",
                &event.id.to_string()[..8]
            )
        );
        let sent = serde_json::to_string(&json!(["EVENT", event])).unwrap();
        assert!(
            label(8, "sending", Some(&sent), None)
                .body
                .starts_with("EVENT kind:1 ")
        );
    }

    #[tokio::test]
    async fn auth_frames_show_received_challenge_and_sent_auth_event() {
        let account = TestAccount::new("auth-traffic");
        let auth_event = account
            .sign(
                fava_event_builder::EventBuilder::new()
                    .kind(fava_primitives::KIND_AUTH)
                    .tag(fava_primitives::Tag::custom(
                        "relay",
                        ["wss://relay.example"],
                    ))
                    .tag(fava_primitives::Tag::custom(
                        "challenge",
                        ["live-challenge"],
                    ))
                    .created_at(fava_primitives::Timestamp::from_secs(1))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
        let received = label(1, "received", Some(r#"["AUTH","live-challenge"]"#), None);
        assert_eq!(received.prefix, "0001 ←");
        assert_eq!(received.body, "AUTH live-challenge");

        let sent_raw = serde_json::to_string(&json!(["AUTH", auth_event])).unwrap();
        let sent = label(2, "sending", Some(&sent_raw), None);
        assert_eq!(sent.prefix, "0002 →");
        assert_eq!(
            sent.body,
            format!(
                "AUTH kind:22242 {} {}",
                short(auth_event.id),
                short(auth_event.pubkey)
            )
        );
    }

    #[test]
    fn the_card_has_one_height_and_one_line_per_frame() {
        let monitor = monitor();
        assert_eq!(TrafficWidget.height(&monitor, 0, 40), PAGE + 2);
        monitor
            .capture
            .transcript
            .record(Traffic::Received(&format!(
                "LONG-BEGIN {} LONG-END",
                "0123456789".repeat(100)
            )));
        record_many(&monitor, 100);
        assert_eq!(TrafficWidget.height(&monitor, 0, 40), PAGE + 2);
        let shown = draw(&monitor, 40, PAGE + 2);
        assert_eq!(shown.len(), usize::from(PAGE) + 2);
        assert!(shown.iter().all(|row| row.chars().count() == 40));
        let header = draw(&monitor, 70, PAGE + 2).remove(0);
        assert!(header.contains("101 frames"), "{header}");
        assert!(header.contains("90–101 of 101"), "{header}");
        assert!(header.contains("page 9/9"), "{header}");
        TrafficWidget.key(&monitor, KeyCode::Home);
        let first = draw(&monitor, 40, PAGE + 2);
        assert!(first[2].contains("0001 ←"), "{}", first[2]);
        assert!(
            first[2].trim_end().ends_with('…'),
            "cut, not wrapped: {}",
            first[2]
        );
        assert!(first[3].contains("message 0"), "next frame on the next row");
    }

    #[test]
    fn paging_moves_by_a_page_and_home_and_end_keep_their_meaning() {
        let monitor = monitor();
        record_many(&monitor, 100);
        assert!(draw(&monitor, 60, PAGE + 2)[13].contains("message 99"));
        assert!(TrafficWidget.key(&monitor, KeyCode::PageUp));
        let shown = draw(&monitor, 60, PAGE + 2);
        assert!(shown[13].contains("message 87"), "{}", shown[13]);
        assert!(shown[0].contains("77–88 of 100"), "{}", shown[0]);
        assert!(TrafficWidget.key(&monitor, KeyCode::Home));
        let first = draw(&monitor, 60, PAGE + 2);
        assert!(first[2].contains("message 0"));
        record_many(&monitor, 1);
        assert_eq!(
            draw(&monitor, 60, PAGE + 2)[2..],
            first[2..],
            "paging back stays pinned"
        );
        assert!(TrafficWidget.key(&monitor, KeyCode::End));
        assert!(draw(&monitor, 60, PAGE + 2)[0].contains("90–101 of 101"));
        assert!(!TrafficWidget.key(&monitor, KeyCode::Char('x')));
    }

    #[test]
    fn slash_filters_live_by_fuzzy_match_over_row_and_raw_and_esc_clears() {
        let monitor = monitor();
        let record = |activity| monitor.capture.transcript.record(activity);
        record(Traffic::Sending(r#"["REQ","fava-2",{"kinds":[1]}]"#));
        record(Traffic::Received(r#"["NOTICE","rate limited"]"#));
        record(Traffic::Received(r#"["EOSE","fava-2"]"#));
        record(Traffic::Received("opaque-payload-xyz"));
        draw(&monitor, 80, PAGE + 2);
        assert!(
            !TrafficWidget.key(&monitor, KeyCode::Char('n')),
            "not searching: keys fall through"
        );
        assert!(TrafficWidget.key(&monitor, KeyCode::Char('/')));
        for character in "ntc".chars() {
            assert!(TrafficWidget.key(&monitor, KeyCode::Char(character)));
        }
        let shown = draw(&monitor, 80, PAGE + 2);
        assert!(shown[0].contains("/ntc▌ 1 match"), "{}", shown[0]);
        assert!(shown[2].contains("NOTICE rate limited"));
        assert!(shown[3].trim().is_empty());
        assert_eq!(TrafficWidget.rows(&monitor, "$t").len(), 1);
        for _ in 0..3 {
            TrafficWidget.key(&monitor, KeyCode::Backspace);
        }
        for character in "xyz".chars() {
            TrafficWidget.key(&monitor, KeyCode::Char(character));
        }
        assert!(draw(&monitor, 80, PAGE + 2)[2].contains("opaque-payload-xyz"));
        assert!(TrafficWidget.key(&monitor, KeyCode::Enter));
        assert!(
            draw(&monitor, 80, PAGE + 2)[0].contains("/xyz 1 match"),
            "filter stays after enter"
        );
        assert!(TrafficWidget.key(&monitor, KeyCode::Esc));
        let shown = draw(&monitor, 80, PAGE + 2);
        assert!(shown[0].contains("4 frames") && !shown[0].contains("match"));
        assert!(
            !TrafficWidget.key(&monitor, KeyCode::Esc),
            "nothing to clear: Esc leaves the card"
        );
    }

    #[tokio::test]
    async fn a_row_prints_its_exact_frame_with_one_action() {
        let monitor = monitor();
        record_many(&monitor, 3);
        monitor.capture.transcript.record(Traffic::Sent);
        draw(&monitor, 60, PAGE + 2);
        let rows = TrafficWidget.rows(&monitor, "$traffic");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].actions[0].line, "$traffic.entries.1.raw");
        let bindings = crate::engine::Bindings::default();
        bindings.bind("traffic", Value::Native(Native::App(Arc::new(monitor))));
        let outcome = crate::app::tests::play_init::<crate::bindings::Repl>(
            None,
            bindings,
            true,
            &["$traffic.entries.1.raw"],
            &[],
            &[],
        )
        .await;
        assert!(outcome.passed, "{}", outcome.err);
        assert_eq!(outcome.out, "\"message 1\"\n");
    }
}
