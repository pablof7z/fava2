//! `fava_feed`: `Feed`, one ordered list merged from several subscriptions, with older pages on
//! demand and each relay's paging state. The widget is in [`feed_card`].
//!
//! The REPL adds two things the Rust feed does not have, because they are what a card shows and
//! not what an app asks of the feed: `seen_on(id)`, the relays an event was seen on, collected by an
//! `on_event_seen` the REPL puts on every builder it hands the feed, and `reveal()`, which shows
//! the events the card held back as new.

use std::any::Any;
use std::sync::{Arc, Mutex};

use fava_feed::{Feed, RelayPaging, RelayStatus};
use fava_live::{Changes, Live};
use fava_primitives::Event;
use serde_json::json;

mod feed_card;
mod seen;

use super::{native, params};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, LiveView, Native, Value};
use seen::{Held, Seen, Shown};

pub fn fava_feed() -> Module {
    Module::new("fava_feed").with_type(
        TypeBinding::new(
            "Feed",
            vec![
                Function::sync(
                    "new",
                    None,
                    params![("subscriptions", "impl IntoIterator<Item = SubscribeBuilder>")],
                    "pub fn new(subscriptions: impl IntoIterator<Item = SubscribeBuilder>) -> Feed",
                    "Starts the described subscriptions as the feed's own, one request per filter, and merges them into one list, newest first, each event once.",
                    |call| {
                        let builders = call.convert(0, |value| convert::list(value, builder))?;
                        let seen = Seen::new();
                        let builders: Vec<_> = builders
                            .into_iter()
                            .map(|builder| {
                                let seen = Arc::clone(&seen);
                                builder.on_event_seen(move |event, relay| seen.record(event.id, relay))
                            })
                            .collect();
                        Ok(Value::Native(Native::App(Arc::new(FeedObject::new(
                            Feed::new(builders),
                            seen,
                        )))))
                    },
                ),
                Function::sync(
                    "events",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn events(&self) -> Live<Vec<Arc<Event>>>",
                    "The events, newest first, ties by event id, each once however many subscriptions and relays supply it.",
                    |call| Ok(native!(Live, call.app::<FeedObject>()?.events_view())),
                ),
                Function::sync(
                    "relays",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn relays(&self) -> Live<Vec<RelayPaging>>",
                    "A row per subscription and relay: head_answered, pages, cursor, and status (not_connected, loading, ready, ended, unpaged, closed with a message).",
                    |call| Ok(native!(Live, call.app::<FeedObject>()?.relays_view())),
                ),
                Function::sync(
                    "load_older",
                    Some(Receiver::Ref),
                    params![("count", "usize")],
                    "pub fn load_older(&self, count: usize)",
                    "Asks every relay of every subscription for up to count events older than the oldest the feed shows from that relay. Pages add up; events join the list as they arrive.",
                    |call| {
                        let count = call.convert(0, convert::unsigned_32)?;
                        call.app::<FeedObject>()?
                            .feed
                            .load_older(usize::try_from(count).map_err(|_| {
                                Failure::repl("argument `count: usize`: too large")
                            })?);
                        Ok(Value::Null)
                    },
                ),
                Function::sync(
                    "seen_on",
                    Some(Receiver::Ref),
                    params![("id", "EventId")],
                    "REPL only: fn seen_on(&self, id: EventId) -> Vec<RelayUrl>",
                    "The relays an EVENT frame of this event arrived from on any of the feed's requests, the first requests and pages alike.",
                    |call| {
                        let id = call.event_id(0)?;
                        Ok(Value::List(
                            call.app::<FeedObject>()?
                                .seen
                                .of(&id)
                                .into_iter()
                                .map(|relay| Value::Text(relay.to_string()))
                                .collect(),
                        ))
                    },
                ),
                Function::sync(
                    "reveal",
                    Some(Receiver::Ref),
                    params![],
                    "REPL only: fn reveal(&self)",
                    "Shows the events the card held back as new. The list (`events`) never holds anything back.",
                    |call| {
                        call.app::<FeedObject>()?.reveal();
                        Ok(Value::Null)
                    },
                ),
            ],
        )
        .with_widget(feed_card::FeedCard),
    )
}

fn builder(value: &Value) -> Result<fava::SubscribeBuilder, String> {
    match value {
        Value::Native(Native::SubscribeBuilder(builder)) => Ok(builder.builder()),
        _ => Err("expected SubscribeBuilder".to_owned()),
    }
}

/// A feed kept across lines.
pub(crate) struct FeedObject {
    feed: Feed,
    events: Live<Vec<Arc<Event>>>,
    relays: Live<Vec<RelayPaging>>,
    seen: Arc<Seen>,
    held: Mutex<Held>,
}

impl FeedObject {
    fn new(feed: Feed, seen: Arc<Seen>) -> Self {
        let (events, relays) = (feed.events(), feed.relays());
        Self {
            feed,
            events,
            relays,
            seen,
            held: Mutex::new(Held::default()),
        }
    }

    fn events_view(&self) -> LiveView {
        LiveView::new(self.events.clone(), |events| events_value(events))
    }

    fn relays_view(&self) -> LiveView {
        LiveView::new(self.relays.clone(), |rows| relays_value(rows))
    }

    /// The events the card draws and how many it holds back.
    fn shown(&self) -> Shown {
        self.held
            .lock()
            .expect("feed card poisoned")
            .shown(&self.events.snapshot(), &self.relays.snapshot())
    }

    fn reveal(&self) {
        let (events, relays) = (self.events.snapshot(), self.relays.snapshot());
        let mut held = self.held.lock().expect("feed card poisoned");
        held.shown(&events, &relays);
        held.reveal(&events);
    }

    fn pending(&self) -> usize {
        self.shown().pending
    }
}

fn events_value(events: &[Arc<Event>]) -> Value {
    Value::List(
        events
            .iter()
            .map(|event| Value::Native(Native::Event(Box::new(event.as_ref().clone()))))
            .collect(),
    )
}

/// The word a status reads as, and the `CLOSED` message it carries.
pub(crate) fn status_word(status: &RelayStatus) -> (&'static str, Option<&str>) {
    match status {
        RelayStatus::NotConnected => ("not_connected", None),
        RelayStatus::Loading => ("loading", None),
        RelayStatus::Ready => ("ready", None),
        RelayStatus::Ended => ("ended", None),
        RelayStatus::Unpaged => ("unpaged", None),
        RelayStatus::Closed(message) => ("closed", Some(message)),
    }
}

fn relays_value(rows: &[RelayPaging]) -> Value {
    Value::List(
        rows.iter()
            .map(|row| {
                let (status, message) = status_word(&row.status);
                Value::Object(
                    [
                        ("subscription", Value::Number(row.subscription.into())),
                        ("relay", Value::Text(row.relay.to_string())),
                        ("head_answered", Value::Bool(row.head_answered)),
                        ("pages", Value::Number(row.pages.into())),
                        (
                            "cursor",
                            row.cursor
                                .map_or(Value::Null, |at| Value::Number(at.as_secs().into())),
                        ),
                        ("status", Value::Text(status.to_owned())),
                        (
                            "message",
                            message.map_or(Value::Null, |text| Value::Text(text.to_owned())),
                        ),
                    ]
                    .into_iter()
                    .map(|(name, value)| (name.to_owned(), value))
                    .collect(),
                )
            })
            .collect(),
    )
}

impl AppObject for FeedObject {
    fn type_name(&self) -> &'static str {
        "Feed"
    }

    fn render(&self) -> serde_json::Value {
        let events = self.events.snapshot();
        json!({
            "event_count": events.len(),
            "events": events_value(&events).to_json(false),
            "relays": relays_value(&self.relays.snapshot()).to_json(false),
            "pending": self.pending(),
        })
    }

    fn field(&self, name: &str) -> Option<Value> {
        match name {
            "events" => Some(Value::Native(Native::Live(self.events_view()))),
            "event_count" => Some(Value::Number(self.events.snapshot().len().into())),
            "relays" => Some(Value::Native(Native::Live(self.relays_view()))),
            "pending" => Some(Value::Number(self.pending().into())),
            _ => None,
        }
    }

    fn watch(&self) -> Vec<Changes> {
        vec![
            self.events.changes(),
            self.relays.changes(),
            self.seen.changes(),
        ]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
