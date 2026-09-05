//! NIP-01 WebSocket envelope translation.
//!
//! This crate deliberately has no relay lifecycle or retry logic.  It
//! translates one complete WebSocket text message at a time and provides the
//! short-lived socket runtime used by assembly. `fava-relays` still owns the
//! identity and meaning of the socket that carried it.

use futures_util::{SinkExt, StreamExt};
use nostr::prelude::{Event, EventId, Filter};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundFrame {
    Req {
        subscription_id: String,
        filters: Vec<Filter>,
    },
    Event {
        event: Event,
    },
    Close {
        subscription_id: String,
    },
    Auth {
        event: Event,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboundFrame {
    Event {
        subscription_id: String,
        event: Event,
    },
    Eose {
        subscription_id: String,
    },
    Closed {
        subscription_id: String,
        message: String,
    },
    Ok {
        event_id: EventId,
        accepted: bool,
        message: Option<String>,
    },
    Auth {
        challenge: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(String);

impl WireError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WireError {}

/// A connected WebSocket carrying NIP-01 text frames.
///
/// A connection has no relay identity, retry policy, or interpretation of
/// frames. The assembly that opened it associates it with a Relays-owned
/// `ConnectionId` and feeds received frames back through that owner.
#[derive(Clone)]
pub struct Connection {
    outbound: mpsc::Sender<OutboundFrame>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionError(String);

impl ConnectionError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConnectionError {}

impl Connection {
    /// Open one socket and return a command handle plus its decoded inbound
    /// stream. A closed socket reports exactly one terminal error on `inbound`.
    pub async fn open(
        url: &str,
    ) -> Result<(Self, mpsc::Receiver<Result<InboundFrame, ConnectionError>>), ConnectionError>
    {
        let (socket, _) = tokio_tungstenite::connect_async(url)
            .await
            .map_err(|error| ConnectionError::new(error.to_string()))?;
        let (mut sink, mut stream) = socket.split();
        let (outbound, mut outbound_rx) = mpsc::channel(32);
        let (inbound_tx, inbound_rx) = mpsc::channel(32);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    frame = outbound_rx.recv() => {
                        let Some(frame) = frame else {
                            let _ = sink.close().await;
                            return;
                        };
                        let text = match encode(&frame) {
                            Ok(text) => text,
                            Err(error) => {
                                let _ = inbound_tx.send(Err(ConnectionError::new(error.to_string()))).await;
                                return;
                            }
                        };
                        if let Err(error) = sink.send(Message::Text(text.into())).await {
                            let _ = inbound_tx.send(Err(ConnectionError::new(error.to_string()))).await;
                            return;
                        }
                    }
                    message = stream.next() => match message {
                        Some(Ok(Message::Text(text))) => match decode(text.as_str()) {
                            Ok(frame) => {
                                if inbound_tx.send(Ok(frame)).await.is_err() {
                                    return;
                                }
                            }
                            Err(error) => {
                                if inbound_tx.send(Err(ConnectionError::new(error.to_string()))).await.is_err() {
                                    return;
                                }
                            }
                        },
                        Some(Ok(Message::Close(frame))) => {
                            let reason = frame
                                .map(|frame| frame.reason.to_string())
                                .unwrap_or_else(|| "WebSocket closed".into());
                            let _ = inbound_tx.send(Err(ConnectionError::new(reason))).await;
                            return;
                        }
                        Some(Ok(_)) => {}
                        Some(Err(error)) => {
                            let _ = inbound_tx.send(Err(ConnectionError::new(error.to_string()))).await;
                            return;
                        }
                        None => {
                            let _ = inbound_tx.send(Err(ConnectionError::new("WebSocket stream ended"))).await;
                            return;
                        }
                    },
                }
            }
        });

        Ok((Self { outbound }, inbound_rx))
    }

    pub async fn send(&self, frame: OutboundFrame) -> Result<(), ConnectionError> {
        self.outbound
            .send(frame)
            .await
            .map_err(|_| ConnectionError::new("WebSocket connection is closed"))
    }
}

pub fn encode(frame: &OutboundFrame) -> Result<String, WireError> {
    let value = match frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => {
            let mut values = vec![
                Value::String("REQ".into()),
                Value::String(subscription_id.clone()),
            ];
            values.extend(
                filters
                    .iter()
                    .map(|filter| serde_json::to_value(filter).expect("nostr filter serializes")),
            );
            Value::Array(values)
        }
        OutboundFrame::Event { event } => json!(["EVENT", event]),
        OutboundFrame::Close { subscription_id } => json!(["CLOSE", subscription_id]),
        OutboundFrame::Auth { event } => json!(["AUTH", event]),
    };
    serde_json::to_string(&value).map_err(|error| WireError::new(error.to_string()))
}

/// Decode NIP-01 frames needed by Slice 4.  `EOSE` deliberately accepts and
/// ignores trailing extensions (for example NIP-67 hints); they do not change
/// request state in this layer.
pub fn decode(text: &str) -> Result<InboundFrame, WireError> {
    let Value::Array(values) =
        serde_json::from_str::<Value>(text).map_err(|error| WireError::new(error.to_string()))?
    else {
        return Err(WireError::new("frame is not an array"));
    };
    let Some(kind) = values.first().and_then(Value::as_str) else {
        return Err(WireError::new("frame has no string kind"));
    };
    let string = |index: usize| -> Result<String, WireError> {
        values
            .get(index)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| WireError::new(format!("{kind} frame field {index} is not a string")))
    };
    match kind {
        "EVENT" => Ok(InboundFrame::Event {
            subscription_id: string(1)?,
            event: serde_json::from_value(
                values
                    .get(2)
                    .cloned()
                    .ok_or_else(|| WireError::new("EVENT is missing event"))?,
            )
            .map_err(|error| WireError::new(error.to_string()))?,
        }),
        "EOSE" => Ok(InboundFrame::Eose {
            subscription_id: string(1)?,
        }),
        "CLOSED" => Ok(InboundFrame::Closed {
            subscription_id: string(1)?,
            message: string(2)?,
        }),
        "OK" => Ok(InboundFrame::Ok {
            event_id: serde_json::from_value(
                values
                    .get(1)
                    .cloned()
                    .ok_or_else(|| WireError::new("OK is missing event id"))?,
            )
            .map_err(|error| WireError::new(error.to_string()))?,
            accepted: values
                .get(2)
                .and_then(Value::as_bool)
                .ok_or_else(|| WireError::new("OK accepted field is not a bool"))?,
            message: values.get(3).map(|_| string(3)).transpose()?,
        }),
        "AUTH" => Ok(InboundFrame::Auth {
            challenge: string(1)?,
        }),
        other => Err(WireError::new(format!("unsupported inbound frame {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::{Connection, InboundFrame, OutboundFrame, decode, encode};
    use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind};

    #[test]
    fn req_and_close_are_exact_nip01_arrays() {
        assert_eq!(
            encode(&OutboundFrame::Req {
                subscription_id: "r1".into(),
                filters: vec![Filter::new()],
            })
            .unwrap(),
            "[\"REQ\",\"r1\",{}]"
        );
        assert_eq!(
            encode(&OutboundFrame::Close {
                subscription_id: "r1".into()
            })
            .unwrap(),
            "[\"CLOSE\",\"r1\"]"
        );
    }

    #[test]
    fn eose_trailing_extensions_are_ignored() {
        assert_eq!(
            decode("[\"EOSE\",\"r1\",{\"more\":true,\"auth\":true}]").unwrap(),
            InboundFrame::Eose {
                subscription_id: "r1".into()
            }
        );
    }

    #[test]
    fn event_and_relay_answers_round_trip_without_shape_loss() {
        let event = EventBuilder::new(Kind::TextNote, "wire")
            .finalize(&Keys::generate())
            .unwrap();
        let encoded = encode(&OutboundFrame::Event {
            event: event.clone(),
        })
        .unwrap();
        assert_eq!(
            decode(&format!(
                "[\"EVENT\",\"r1\",{}]",
                serde_json::to_string(&event).unwrap()
            ))
            .unwrap(),
            InboundFrame::Event {
                subscription_id: "r1".into(),
                event: event.clone(),
            }
        );
        assert!(encoded.starts_with("[\"EVENT\","));
        assert_eq!(
            decode(&format!("[\"OK\",\"{}\",false,\"blocked\"]", event.id)).unwrap(),
            InboundFrame::Ok {
                event_id: event.id,
                accepted: false,
                message: Some("blocked".into()),
            }
        );
        assert_eq!(
            decode("[\"CLOSED\",\"r1\",\"closed\"]").unwrap(),
            InboundFrame::Closed {
                subscription_id: "r1".into(),
                message: "closed".into(),
            }
        );
    }

    #[test]
    fn ok_reason_is_optional() {
        let event = EventBuilder::new(Kind::TextNote, "wire")
            .finalize(&Keys::generate())
            .unwrap();
        assert_eq!(
            decode(&format!("[\"OK\",\"{}\",true]", event.id)).unwrap(),
            InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            }
        );
    }

    #[tokio::test]
    async fn connection_runtime_sends_and_decodes_text_frames() {
        use futures_util::{SinkExt, StreamExt};
        use tokio::net::TcpListener;
        use tokio_tungstenite::{accept_async, tungstenite::Message};

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            assert_eq!(
                socket.next().await.unwrap().unwrap().into_text().unwrap(),
                "[\"CLOSE\",\"r1\"]"
            );
            socket.send(Message::Text("[\"EOSE\",\"r1\"]".into())).await.unwrap();
        });

        let (connection, mut inbound) = Connection::open(&format!("ws://{address}")).await.unwrap();
        connection
            .send(OutboundFrame::Close { subscription_id: "r1".into() })
            .await
            .unwrap();
        assert_eq!(
            inbound.recv().await.unwrap().unwrap(),
            InboundFrame::Eose { subscription_id: "r1".into() }
        );
        server.await.unwrap();
    }
}
