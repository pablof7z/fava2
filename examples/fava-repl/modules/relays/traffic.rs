//! The REPL's raw traffic collector. The connection only invokes its callback; this module
//! owns copying, numbering, retaining and printing observations.

use std::any::Any;
use std::sync::{Arc, Mutex};

use fava_live::{Changes, Value as LiveValue};
use fava_primitives::RelayUrl;
use fava_relay::{Traffic, TransportConnection};
use serde_json::{Value as Json, json};

use crate::console::{Console, Printed};
use crate::module::{Failure, Function, Receiver, TypeBinding};
use crate::value::{AppObject, Native, Value};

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
    fn record(&self, console: Option<&Console>, relay: &RelayUrl, activity: Traffic<'_>) {
        let (direction, raw, error) = match activity {
            Traffic::Sending(raw) => ("sending", Some(raw), None),
            Traffic::Sent => ("sent", None, None),
            Traffic::SendFailed(error) => ("send_failed", None, Some(error.to_string())),
            Traffic::Received(raw) => ("received", Some(raw), None),
        };
        // Appending and sending to the console share this lock. A slow renderer can lag,
        // but cannot change the order or discard a callback's entry.
        let mut entries = self.entries.lock().expect("REPL traffic poisoned");
        let sequence = entries.len() + 1;
        entries.push(json!({
            "sequence": sequence,
            "relay": relay.to_string(),
            "direction": direction,
            "raw": raw,
            "error": error,
        }));
        if let Some(console) = console {
            console.print(Printed::Traffic {
                sequence,
                relay: relay.to_string(),
                direction,
                raw: raw.map(str::to_owned),
                error,
            });
        }
        self.revision.set(sequence as u64).expect("traffic is open");
    }
}

struct Monitor {
    connection: Arc<dyn TransportConnection>,
    transcript: Arc<Transcript>,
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
                let console = call.passwords.clone();
                target
                    .on_traffic(Some(Arc::new(move |relay, activity| {
                        recorded.record(console.as_ref(), relay, activity);
                    })))
                    .await
                    .map_err(|error| Failure::call(&error))?;
                Ok(Value::Native(Native::App(Arc::new(Monitor {
                    connection: target,
                    transcript,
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
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::Ask;

    #[test]
    fn raw_callbacks_are_retained_and_printed_without_decoding_or_coalescing() {
        let (console, mut requests) = Console::new(false);
        let transcript = Transcript::default();
        let relay = RelayUrl::parse("ws://127.0.0.1:7777").unwrap();
        let raw = "  [\"UNKNOWN\", {\"untouched\": true}]  ";
        for activity in [
            Traffic::Sending("[\"REQ\",\"one\",{}]"),
            Traffic::Received("this is not JSON"),
            Traffic::Received(raw),
            Traffic::Received(raw),
            Traffic::Sent,
        ] {
            transcript.record(Some(&console), &relay, activity);
        }
        let entries = transcript.entries.lock().unwrap();
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[1]["raw"], "this is not JSON");
        assert_eq!(entries[2]["raw"], raw);
        assert_eq!(entries[3]["raw"], raw);
        for sequence in 1..=5 {
            let Ask::Print(printed) = requests.try_recv().unwrap() else {
                panic!("traffic prints")
            };
            assert!(
                printed
                    .plain(false)
                    .1
                    .starts_with(&format!("{sequence:04} "))
            );
        }
        assert!(requests.try_recv().is_err());
    }
}
