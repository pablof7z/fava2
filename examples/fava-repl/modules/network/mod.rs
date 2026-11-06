//! `network`: `Network`, a transport that can be taken offline, for trying fava's offline-first
//! behavior. It is the REPL's own: no fava crate has it, and it wraps any `fava_relay::Transport`.
//! Its widget is in [`card`].

use std::any::Any;
use std::sync::Arc;

use fava_live::Changes;
use fava_relay::Transport;
use serde_json::json;

mod card;
mod switch;

use super::fava_transport_websocket::TransportObject;
use super::objects::app;
use super::params;
use crate::module::{Function, Module, Receiver, TypeBinding};
use crate::value::{AppObject, Value};
use switch::Switch;

/// A `Network`: the transport `FavaRelayPools::builder` takes, with a switch.
pub(super) struct NetworkObject(Switch);

impl NetworkObject {
    pub(super) fn transport(&self) -> Arc<dyn Transport> {
        Arc::new(self.0.clone())
    }
}

impl AppObject for NetworkObject {
    fn type_name(&self) -> &'static str {
        "Network"
    }

    fn render(&self) -> serde_json::Value {
        json!({ "online": self.0.is_online() })
    }

    fn field(&self, name: &str) -> Option<Value> {
        (name == "online").then(|| Value::Bool(self.0.is_online()))
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.0.online_live().changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub fn network() -> Module {
    Module::new("network").with_type(
        TypeBinding::new(
            "Network",
            vec![
                Function::sync(
                    "new",
                    None,
                    params![("transport", "Arc<dyn Transport>")],
                    "pub fn new(transport: Arc<dyn Transport>) -> Network",
                    "A transport that behaves as `transport` until `offline()`. Give it to `FavaRelayPools::builder` where the transport goes.",
                    |call| {
                        let transport = Arc::clone(
                            &call.app_arg::<TransportObject>(0, "WebSocketTransport")?.0,
                        );
                        Ok(app(NetworkObject(Switch::new(transport))))
                    },
                ),
                Function::sync(
                    "offline",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn offline(&self)",
                    "Closes every open connection; every connect after it fails with \"offline\" until `online()`.",
                    |call| {
                        call.app::<NetworkObject>()?.0.offline();
                        Ok(Value::Null)
                    },
                ),
                Function::sync(
                    "online",
                    Some(Receiver::Ref),
                    params![],
                    "pub fn online(&self)",
                    "Lets connects through again. Relays reconnect on their own, after their current retry wait, and resume REQs and deliveries.",
                    |call| {
                        call.app::<NetworkObject>()?.0.online();
                        Ok(Value::Null)
                    },
                ),
            ],
        )
        .with_widget(card::NetworkCard),
    )
}
