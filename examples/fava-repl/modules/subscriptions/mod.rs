//! The REPL's `subscriptions` module: `query`, a live read whose authors change, which needs a
//! `Live::map` closure no line can write until fava has a reactive follows filter
//! (`docs/specs/e2e-apps.md`, A75 item 4).

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::Arc;

use fava::{Fava, Filter, Subscription};
use fava_follows::follows;
use fava_live::{Changes, Live, Value as Settable};
use fava_primitives::{Event, Kind, PublicKey, RelayUrl};
use fava_router_fallback::FallbackRouter;
use serde_json::json;

mod subscription_card;

pub(crate) use subscription_card::{Ending, SubscriptionCard};

use super::params;
use crate::collect::collect_events;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, LiveView, Native, Value};

/// `subscriptions`: `query` and its `Query`.
pub(super) fn subscriptions() -> Module {
    Module::new("subscriptions")
        .function(Function::sync(
            "query",
            None,
            params![
                ("relay", "RelayUrl"),
                ("direct", "PublicKey"),
                ("live_author", "PublicKey"),
                ("viewer", "PublicKey")
            ],
            "pub fn query(relay: RelayUrl, direct: PublicKey, live_author: PublicKey, viewer: PublicKey) -> Query",
            "A subscription to kind-1 notes on one relay whose authors are three branches of one live set: `direct` fixed, `live_author` a value `set_author` changes, and the keys `viewer`'s kind-3 list follows.",
            |call| {
                let relay = call.relay_url(0)?;
                let direct = call.public_key(1)?;
                let live_author = call.public_key(2)?;
                let viewer = call.public_key(3)?;
                // `follows` names no relay: routing sends its kind-3 read, so the relay joins the
                // session's fallback router, which `--routers fallback` installs.
                if call
                    .state::<crate::app::RouterOptions>()?
                    .fallback
                    .is_none()
                {
                    return Err(Failure::repl(
                        "query() routes its follows read through the fallback router: start with `--routers fallback`",
                    ));
                }
                call.fava().router::<FallbackRouter>().add(relay.clone());
                let query = open_query(call.fava(), relay, direct, live_author, viewer);
                Ok(Value::Native(Native::App(Arc::new(query))))
            },
        ))
        .with_type(TypeBinding::new(
            "Query",
            vec![Function::sync(
                "set_author",
                Some(Receiver::Ref),
                params![("author", "PublicKey")],
                "pub fn set_author(&self, author: PublicKey)",
                "Sets the query's live author; the subscription's filters follow.",
                |call| {
                    let author = call.public_key(0)?;
                    call.app::<Query>()?
                        .author
                        .set(author)
                        .map_err(|error| Failure::call(&error))?;
                    Ok(Value::Null)
                },
            )],
        ))
}

/// A live query kept across lines, with the author it lets a script change.
struct Query {
    /// Keeps the relay demand open.
    _subscription: Subscription,
    events: Live<Arc<[Arc<Event>]>>,
    author: Settable<PublicKey>,
}

fn open_query(
    fava: &Fava,
    relay: RelayUrl,
    direct: PublicKey,
    live_author: PublicKey,
    viewer: PublicKey,
) -> Query {
    let followed = follows(fava, viewer);
    let author = Settable::new(live_author);
    let authors = Live::fixed(BTreeSet::from([direct]))
        .zip(&author.live())
        .zip(&followed)
        .map(|(chosen, followed)| {
            let (fixed, live) = &**chosen;
            fixed
                .iter()
                .copied()
                .chain([**live])
                .chain(followed.iter().copied())
                .collect::<BTreeSet<PublicKey>>()
        });
    let (subscription, events, _) = collect_events(
        fava.subscribe(Filter::new().kinds(Kind::TEXT_NOTE).authors(authors))
            .only_on_relays([relay]),
    );
    Query {
        _subscription: subscription,
        events,
        author,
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

impl AppObject for Query {
    fn type_name(&self) -> &'static str {
        "Query"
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
            "events" => Some(Value::Native(Native::Live(LiveView::new(
                self.events.clone(),
                |events| events_value(events),
            )))),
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
