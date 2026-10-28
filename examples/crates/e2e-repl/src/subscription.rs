//! `/subscribe`, `/wait` and `/close`: live subscriptions kept as objects.
//!
//! A subscription object holds a real `Scoped::subscribe` [`Subscription`] and the events its
//! callback collected. Reading the object shows the current state; nothing here keeps a copy.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use clap::Args;
use fava::Subscription;
use fava_live::Live;
use fava_primitives::{Event, EventId, Filter, Kind, SingleLetterTag, Timestamp};
use fava_relay::ReqState;
use serde_json::Value;

use crate::scope::ScopeObjects;
use crate::{
    Binding, CommandError, Edit, ObjectId, ObjectRef, Objects, Output, Session, collect_events,
    event_output, parse_object, parse_public_key, wait_for_events,
};

/// `/subscribe`: opens a live subscription and returns it. It reads as
/// `{ eose, event_count, events, closed }`.
///
/// `events` are the events the subscription holds now, newest first. `eose` is true when the
/// subscription has at least one relay request and every one of its relay requests has received
/// EOSE and none was closed by its relay. A subscription with no relay request, which is what
/// a scope with no relay work has, reads `false` and stays so; so does one whose routers have not
/// yet chosen a relay.
#[derive(Args)]
pub struct SubscribeCommand {
    /// A NIP-01 filter object, or an array of them: `ids`, `authors`, `kinds`, `since`, `until`,
    /// `limit` and `#<letter>` tags.
    filters: String,
    /// A `/scope new` result; the default scope when omitted.
    #[arg(long, value_parser = parse_object)]
    scope: Option<ObjectId>,
}

impl SubscribeCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        let filters = parse_filters(&self.filters)?;
        let scoped = match self.scope {
            Some(id) => {
                let scope = session.state::<ScopeObjects>().get(id)?.clone();
                session.fava().scoped(scope)
            }
            None => session.fava().default(),
        };
        let (subscription, events) = collect_events(&scoped, filters);
        let id = session.new_object::<SubscriptionObjects>();
        session.state::<SubscriptionObjects>().0.insert(
            id,
            Held::Open(Box::new(Open {
                subscription,
                events,
            })),
        );
        Ok(ObjectRef::App(id).into())
    }
}

/// `/wait`: returns the subscription once every relay request of it has EOSE (a relay closing a
/// request fails it) and, when `--event-count` is given, it holds exactly that many events.
#[derive(Args)]
pub struct WaitCommand {
    /// The subscription, such as `$sub1`.
    #[arg(value_parser = parse_object)]
    subscription: ObjectId,
    /// Also wait until the subscription holds exactly this many events.
    #[arg(long)]
    event_count: Option<usize>,
}

impl WaitCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        let (subscription, mut events) = session
            .state::<SubscriptionObjects>()
            .open(self.subscription)?;
        wait_for_events(subscription, &mut events, |held, _| {
            self.event_count.is_none_or(|count| held.len() == count)
        })
        .await?;
        Ok(ObjectRef::App(self.subscription).into())
    }
}

/// `/close`: drops the subscription and its relay requests and returns it. A closed subscription
/// reads `{ closed: true, eose: false, event_count: 0, events: [] }` and ignores later events.
#[derive(Args)]
pub struct CloseCommand {
    /// The subscription, such as `$sub1`.
    #[arg(value_parser = parse_object)]
    subscription: ObjectId,
}

impl CloseCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        let held = session
            .state::<SubscriptionObjects>()
            .0
            .get_mut(&self.subscription)
            .ok_or_else(not_a_subscription)?;
        if matches!(held, Held::Closed) {
            return Err(CommandError::new("the subscription is already closed"));
        }
        *held = Held::Closed;
        Ok(ObjectRef::App(self.subscription).into())
    }
}

fn not_a_subscription() -> CommandError {
    CommandError::new("not a subscription: expected a `/subscribe` result")
}

type Events = Live<Arc<[Arc<Event>]>>;

struct Open {
    subscription: Subscription,
    events: Events,
}

enum Held {
    Open(Box<Open>),
    Closed,
}

/// The session's subscription objects.
#[derive(Default)]
pub(crate) struct SubscriptionObjects(BTreeMap<ObjectId, Held>);

impl SubscriptionObjects {
    fn get(&self, id: ObjectId) -> Result<&Held, CommandError> {
        self.0.get(&id).ok_or_else(not_a_subscription)
    }

    /// The live subscription and a view of its events; a closed one fails.
    fn open(&self, id: ObjectId) -> Result<(&Subscription, Events), CommandError> {
        match self.get(id)? {
            Held::Open(open) => Ok((&open.subscription, open.events.clone())),
            Held::Closed => Err(CommandError::new("the subscription is closed")),
        }
    }
}

/// True when the subscription has relay requests and every one has EOSE and is not closed.
fn eose(subscription: &Subscription) -> bool {
    let requests = subscription.requests().snapshot();
    !requests.is_empty()
        && requests.iter().all(|request| {
            let progress = request.progress.snapshot();
            progress.eose && !matches!(progress.state, ReqState::Closed(_))
        })
}

impl Objects for SubscriptionObjects {
    fn inspect(&self, id: ObjectId) -> Result<Output, CommandError> {
        let (closed, eose, events) = match self.get(id)? {
            Held::Open(open) => (
                false,
                eose(&open.subscription),
                open.events
                    .snapshot()
                    .iter()
                    .map(|event| event_output(event))
                    .collect(),
            ),
            Held::Closed => (true, false, Vec::new()),
        };
        Ok(Output::record([
            ("closed", closed.into()),
            ("eose", eose.into()),
            ("event_count", (events.len() as u64).into()),
            ("events", Output::List(events)),
        ]))
    }

    fn edit(&mut self, id: ObjectId, _: &str, _: Edit) -> Result<(), CommandError> {
        self.get(id)?;
        Err(CommandError::new("a subscription's fields are read-only"))
    }
}

/// One filter object or an array of them, read into `Filter`s. A key outside NIP-01's is an error.
pub(crate) fn parse_filters(text: &str) -> Result<Vec<Filter>, CommandError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| CommandError::new(format!("filters are not JSON: {error}")))?;
    let filters = match value {
        Value::Array(items) if !items.is_empty() => items,
        Value::Array(_) => return Err(CommandError::new("an array of filters is empty")),
        object @ Value::Object(_) => vec![object],
        _ => {
            return Err(CommandError::new(
                "filters are a JSON object or an array of objects",
            ));
        }
    };
    filters.iter().map(parse_filter).collect()
}

fn parse_filter(value: &Value) -> Result<Filter, CommandError> {
    let Value::Object(fields) = value else {
        return Err(CommandError::new("a filter is a JSON object"));
    };
    let mut filter = Filter::new();
    for (key, value) in fields {
        filter = match key.as_str() {
            "ids" => filter.ids(
                strings(key, value)?
                    .map(|id| {
                        id.parse::<EventId>()
                            .map_err(|error| CommandError::from_error(&error))
                    })
                    .collect::<Result<BTreeSet<_>, _>>()?,
            ),
            "authors" => filter.authors(
                strings(key, value)?
                    .map(parse_public_key)
                    .collect::<Result<BTreeSet<_>, _>>()?,
            ),
            "kinds" => filter.kinds(
                items(key, value)?
                    .iter()
                    .map(|kind| {
                        kind.as_u64()
                            .and_then(|kind| u16::try_from(kind).ok())
                            .map(Kind::from)
                            .ok_or_else(|| {
                                CommandError::new("`kinds` are whole numbers up to 65535")
                            })
                    })
                    .collect::<Result<BTreeSet<_>, _>>()?,
            ),
            "since" => filter.since(Timestamp::from_secs(number(key, value)?)),
            "until" => filter.until(Timestamp::from_secs(number(key, value)?)),
            "limit" => filter.limit(
                usize::try_from(number(key, value)?)
                    .map_err(|error| CommandError::from_error(&error))?,
            ),
            tag if tag.starts_with('#') => {
                let letter: SingleLetterTag = tag[1..].parse().map_err(|_| {
                    CommandError::new(format!("`{tag}` is not a single-letter tag"))
                })?;
                filter.custom_tags(letter, strings(key, value)?)
            }
            other => {
                return Err(CommandError::new(format!(
                    "`{other}` is not a filter field"
                )));
            }
        };
    }
    Ok(filter)
}

fn items<'a>(key: &str, value: &'a Value) -> Result<&'a [Value], CommandError> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| CommandError::new(format!("`{key}` is a list")))
}

fn strings<'a>(
    key: &str,
    value: &'a Value,
) -> Result<impl Iterator<Item = &'a str> + use<'a>, CommandError> {
    let items = items(key, value)?;
    if items.iter().any(|item| !item.is_string()) {
        return Err(CommandError::new(format!("`{key}` is a list of text")));
    }
    Ok(items.iter().filter_map(Value::as_str))
}

fn number(key: &str, value: &Value) -> Result<u64, CommandError> {
    value
        .as_u64()
        .ok_or_else(|| CommandError::new(format!("`{key}` is a whole number")))
}

#[cfg(test)]
mod tests {
    use fava_primitives::PublicKey;
    use serde_json::json;

    use super::*;
    use crate::Commands;

    #[derive(clap::Subcommand)]
    enum Mount {
        Close(CloseCommand),
    }

    impl Commands for Mount {
        async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
            match self {
                Self::Close(command) => command.run(session).await,
            }
        }
    }

    #[tokio::test]
    async fn a_closed_subscription_reads_empty_and_cannot_be_closed_or_waited_on_again() {
        let mut session = Session::new::<Mount>().unwrap();
        // No relay work: the subscription has no relay request, so its EOSE stays false.
        let scope = crate::ScopeCommand::New {
            relays: Vec::new(),
            exclusive_relays: Vec::new(),
            account: None,
        };
        let Binding::Reference(ObjectRef::App(scope)) = scope.run(&mut session).await.unwrap()
        else {
            panic!("a scope is an object");
        };
        let subscribe = SubscribeCommand {
            filters: r#"{"kinds":[1]}"#.into(),
            scope: Some(scope),
        };
        let Binding::Reference(ObjectRef::App(id)) = subscribe.run(&mut session).await.unwrap()
        else {
            panic!("a subscription is an object");
        };
        let objects = session.state::<SubscriptionObjects>();
        let open = objects.inspect(id).unwrap().to_json();
        assert_eq!(open["closed"], false);
        assert_eq!(open["eose"], false);
        assert_eq!(open["event_count"], 0);

        let close = || CloseCommand { subscription: id };
        close().run(&mut session).await.unwrap();
        let closed = session.state::<SubscriptionObjects>().inspect(id).unwrap();
        assert_eq!(closed.to_json()["closed"], true);
        assert_eq!(
            close().run(&mut session).await.err().unwrap().message(),
            "the subscription is already closed"
        );
        let wait = WaitCommand {
            subscription: id,
            event_count: None,
        };
        assert_eq!(
            wait.run(&mut session).await.err().unwrap().message(),
            "the subscription is closed"
        );
    }

    #[test]
    fn an_object_and_an_array_of_one_read_the_same() {
        let one = parse_filters(r#"{"kinds":[1],"limit":2}"#).unwrap();
        let many = parse_filters(r#"[{"kinds":[1],"limit":2}]"#).unwrap();
        assert_eq!(one, many);
        assert_eq!(one, vec![Filter::new().kind(Kind::TEXT_NOTE).limit(2)]);
    }

    #[test]
    fn every_nip_01_field_is_read() {
        let author = PublicKey::from_hex(&"ab".repeat(32)).unwrap();
        let filters = parse_filters(
            &json!({
                "authors": [author.to_hex()],
                "kinds": [1, 7],
                "since": 5,
                "until": 9,
                "#t": ["fava"],
            })
            .to_string(),
        )
        .unwrap();
        assert_eq!(
            filters,
            vec![
                Filter::new()
                    .author(author)
                    .kinds([Kind::from(1), Kind::from(7)])
                    .since(Timestamp::from_secs(5))
                    .until(Timestamp::from_secs(9))
                    .hashtag("fava")
            ]
        );
    }

    #[test]
    fn what_is_not_a_filter_is_an_error() {
        for text in [
            "[]",
            "3",
            "[1]",
            r#"{"kind":1}"#,
            r#"{"kinds":"1"}"#,
            r#"{"limit":-1}"#,
            "{",
        ] {
            assert!(parse_filters(text).is_err(), "{text}");
        }
    }
}
