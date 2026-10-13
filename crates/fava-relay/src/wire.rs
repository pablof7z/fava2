use std::fmt;

use nostr::prelude::{Event, EventId, Filter};
use serde_json::{Value as JsonValue, json, value::RawValue};

/// A Nostr frame written to a relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundFrame {
    Event(Event),
    Req {
        subscription_id: String,
        filters: Vec<Filter>,
    },
    Close {
        subscription_id: String,
    },
}

/// A Nostr frame received from a relay.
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
    Notice {
        message: String,
    },
}

/// JSON frame encoding or decoding failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(String);

impl WireError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for WireError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for WireError {}

/// Serializes one Nostr relay frame.
pub fn encode(frame: &OutboundFrame) -> Result<String, WireError> {
    let value = match frame {
        OutboundFrame::Event(event) => json!(["EVENT", event]),
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => {
            let mut frame = vec![
                JsonValue::String("REQ".into()),
                JsonValue::String(subscription_id.clone()),
            ];
            frame.extend(
                filters
                    .iter()
                    .map(|filter| serde_json::to_value(filter).expect("filter serializes")),
            );
            JsonValue::Array(frame)
        }
        OutboundFrame::Close { subscription_id } => json!(["CLOSE", subscription_id]),
    };
    serde_json::to_string(&value).map_err(|error| WireError::new(error.to_string()))
}

/// Decodes one relay message. Unknown well-formed frame kinds are ignored.
pub fn decode(text: &str) -> Result<Option<InboundFrame>, WireError> {
    let values: Vec<&RawValue> =
        serde_json::from_str(text).map_err(|error| WireError::new(error.to_string()))?;
    let kind: String = values
        .first()
        .and_then(|value| serde_json::from_str(value.get()).ok())
        .ok_or_else(|| WireError::new("frame has no string kind"))?;
    let string = |index: usize| -> Result<String, WireError> {
        values
            .get(index)
            .ok_or_else(|| WireError::new(format!("{kind} frame is missing field {index}")))
            .and_then(|value| {
                serde_json::from_str(value.get()).map_err(|_| {
                    WireError::new(format!("{kind} frame field {index} is not a string"))
                })
            })
    };
    let frame = match kind.as_str() {
        "EVENT" => InboundFrame::Event {
            subscription_id: string(1)?,
            event: serde_json::from_str(
                values
                    .get(2)
                    .ok_or_else(|| WireError::new("EVENT is missing event"))?
                    .get(),
            )
            .map_err(|error| WireError::new(error.to_string()))?,
        },
        "EOSE" => InboundFrame::Eose {
            subscription_id: string(1)?,
        },
        "CLOSED" => InboundFrame::Closed {
            subscription_id: string(1)?,
            message: string(2)?,
        },
        "OK" => InboundFrame::Ok {
            event_id: serde_json::from_str(
                values
                    .get(1)
                    .ok_or_else(|| WireError::new("OK is missing event id"))?
                    .get(),
            )
            .map_err(|error| WireError::new(error.to_string()))?,
            accepted: serde_json::from_str(
                values
                    .get(2)
                    .ok_or_else(|| WireError::new("OK is missing accepted"))?
                    .get(),
            )
            .map_err(|_| WireError::new("OK accepted field is not a bool"))?,
            message: Some(string(3)?),
        },
        "NOTICE" => InboundFrame::Notice {
            message: string(1)?,
        },
        _ => return Ok(None),
    };
    Ok(Some(frame))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};

    #[test]
    fn round_trips_event_send_and_decodes_relay_answers() {
        let event = EventBuilder::new(Kind::TextNote, "hello")
            .finalize(&Keys::generate())
            .unwrap();
        let encoded = encode(&OutboundFrame::Event(event.clone())).unwrap();
        assert!(encoded.starts_with("[\"EVENT\","));
        assert!(encoded.contains(&event.id.to_string()));
        assert_eq!(
            decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"saved"]"#).unwrap(),
            Some(InboundFrame::Ok { event_id: EventId::from_byte_array([0; 32]), accepted: true, message: Some("saved".into()) })
        );
    }

    #[test]
    fn rejects_an_ok_without_the_required_message() {
        assert!(
            decode(
                r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true]"#
            )
            .is_err()
        );
    }
}
