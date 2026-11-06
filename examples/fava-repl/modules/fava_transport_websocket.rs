//! `fava_transport_websocket`: `WebSocketTransport`.

use std::sync::Arc;

use fava_relay::Transport;
use fava_transport_websocket::WebSocketTransport;

use super::objects::{app, named_object};
use super::params;
use crate::module::{Function, Module, TypeBinding};
use crate::value::AppObject;

pub(super) struct TransportObject(pub(super) Arc<dyn Transport>);
named_object!(TransportObject, "WebSocketTransport");

pub fn fava_transport_websocket() -> Module {
    Module::new("fava_transport_websocket").with_type(TypeBinding::new(
        "WebSocketTransport",
        vec![Function::sync(
            "new",
            None,
            params![],
            "pub fn new() -> WebSocketTransport",
            "The transport that connects to relays over WebSocket.",
            |_| Ok(app(TransportObject(Arc::new(WebSocketTransport::new())))),
        )],
    ))
}
