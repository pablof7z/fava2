//! `fava_router_outbox`: `Outbox`, and `fava_router_fallback`: `Fallback`.

use std::collections::BTreeSet;

use fava_live::Live;
use fava_primitives::RelayUrl;

use super::{native, params, this};
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::{LiveView, Value};

fn relay_set_view(live: Live<BTreeSet<RelayUrl>>) -> LiveView {
    LiveView::new(live, |relays| {
        Value::List(
            relays
                .iter()
                .map(|relay| Value::Text(relay.to_string()))
                .collect(),
        )
    })
}

pub fn fava_router_outbox() -> Module {
    Module::new("fava_router_outbox").with_type(TypeBinding::new(
        "Outbox",
        vec![
            Function::sync(
                "add",
                Some(Receiver::Ref),
                params![("relay", "RelayUrl")],
                "pub fn add(&self, relay: RelayUrl)",
                "Adds an indexer asked for authors' relay lists; open routes gain what it finds.",
                |call| {
                    this!(call, Outbox).add(call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<BTreeSet<RelayUrl>>",
                "The indexers this router asks.",
                |call| Ok(native!(Live, relay_set_view(this!(call, Outbox).relays()))),
            ),
        ],
    ))
}

pub fn fava_router_fallback() -> Module {
    Module::new("fava_router_fallback").with_type(TypeBinding::new(
        "Fallback",
        vec![
            Function::sync(
                "add",
                Some(Receiver::Ref),
                params![("relay", "RelayUrl")],
                "pub fn add(&self, relay: RelayUrl)",
                "Adds a fallback relay; open routes gain it.",
                |call| {
                    this!(call, Fallback).add(call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<BTreeSet<RelayUrl>>",
                "The relays this router covers authors with.",
                |call| {
                    Ok(native!(
                        Live,
                        relay_set_view(this!(call, Fallback).relays())
                    ))
                },
            ),
        ],
    ))
}
