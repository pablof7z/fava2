//! `fava_feed`: `Source` and `Feed`, one ordered list merged from several subscriptions, with
//! older pages on demand. The widget is in [`feed_card`].

use std::any::Any;
use std::sync::Arc;

use fava_feed::{Feed, Source};
use fava_live::{Changes, Live};
use fava_primitives::Event;
use serde_json::json;

mod feed_card;

use super::{native, params};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, LiveView, Native, Value};

pub fn fava_feed() -> Module {
    Module::new("fava_feed")
        .with_type(TypeBinding::new(
            "Source",
            vec![Function::sync(
                "new",
                None,
                params![("scoped", "&Scoped"), ("filters", "impl Into<FilterInput>")],
                "pub fn new(scoped: &Scoped, filters: impl Into<FilterInput>) -> Source",
                "One place a feed reads from: a Scoped handle, which decides the relays and the account, and the filters read there.",
                |call| {
                    let scoped = call.convert(0, scoped)?;
                    let filters = call.convert(1, convert::filters)?;
                    Ok(Value::Native(Native::App(Arc::new(SourceObject(
                        Source::new(scoped, filters),
                    )))))
                },
            )],
        ))
        .with_type(
            TypeBinding::new(
                "Feed",
                vec![
                    Function::sync(
                        "new",
                        None,
                        params![("sources", "impl IntoIterator<Item = Source>")],
                        "pub fn new(sources: impl IntoIterator<Item = Source>) -> Feed",
                        "Opens every source with subscribe and merges them into one list, newest first, each event once.",
                        |call| {
                            let sources = call.convert(0, |value| convert::list(value, source))?;
                            Ok(Value::Native(Native::App(Arc::new(FeedObject::new(
                                Feed::new(sources),
                            )))))
                        },
                    ),
                    Function::sync(
                        "events",
                        Some(Receiver::Ref),
                        params![],
                        "pub fn events(&self) -> Live<Vec<Arc<Event>>>",
                        "The events, newest first, ties by event id, each once however many sources and relays supply it.",
                        |call| Ok(native!(Live, call.app::<FeedObject>()?.events_view())),
                    ),
                    Function::sync(
                        "load_older",
                        Some(Receiver::Ref),
                        params![("count", "usize")],
                        "pub fn load_older(&self, count: usize)",
                        "Asks every relay of every source for up to count events older than the oldest the feed shows from that relay. Pages add up; events join the list as they arrive.",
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
                ],
            )
            .with_widget(feed_card::FeedCard),
        )
}

fn scoped(value: &Value) -> Result<&fava::Scoped, String> {
    match value {
        Value::Native(Native::Scoped(scoped)) => Ok(scoped),
        _ => Err("expected Scoped".to_owned()),
    }
}

fn source(value: &Value) -> Result<Source, String> {
    match value {
        Value::Native(Native::App(object)) => object
            .as_any()
            .downcast_ref::<SourceObject>()
            .map(|object| object.0.clone())
            .ok_or_else(|| "expected Source".to_owned()),
        _ => Err("expected Source".to_owned()),
    }
}

struct SourceObject(Source);

impl AppObject for SourceObject {
    fn type_name(&self) -> &'static str {
        "Source"
    }

    fn render(&self) -> serde_json::Value {
        json!("Source")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A feed kept across lines.
pub(crate) struct FeedObject {
    feed: Feed,
    events: Live<Vec<Arc<Event>>>,
}

impl FeedObject {
    fn new(feed: Feed) -> Self {
        let events = feed.events();
        Self { feed, events }
    }

    fn events_view(&self) -> LiveView {
        LiveView::new(self.events.clone(), |events| events_value(events))
    }
}

fn events_value(events: &[Arc<Event>]) -> Value {
    Value::List(
        events
            .iter()
            .map(|event| Value::Native(Native::Event(event.as_ref().clone())))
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
        })
    }

    fn field(&self, name: &str) -> Option<Value> {
        match name {
            "events" => Some(Value::Native(Native::Live(self.events_view()))),
            "event_count" => Some(Value::Number(self.events.snapshot().len().into())),
            _ => None,
        }
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.events.changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
