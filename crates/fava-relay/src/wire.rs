use std::fmt;

use nostr::prelude::{Event, EventId, Filter};
use serde_json::{Value as JsonValue, json, value::RawValue};

/// A Nostr frame written to a relay.
///
/// `fava_relay::Relay` builds these for its own wire traffic; see
/// [`encode`]'s example, which encodes one directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundFrame {
    /// A signed event to publish, written as NIP-01 `["EVENT", <event>]`.
    Event(Event),
    /// Opens or replaces one subscription's filters, written as NIP-01
    /// `["REQ", <subscription_id>, <filters...>]`.
    Req {
        /// The subscription id this REQ opens or replaces.
        subscription_id: String,
        /// The filters requested under `subscription_id`.
        filters: Vec<Filter>,
    },
    /// Ends one subscription, written as NIP-01 `["CLOSE", <subscription_id>]`.
    Close {
        /// The subscription id to close.
        subscription_id: String,
    },
}

/// A Nostr frame received from a relay.
///
/// See [`decode`]'s example, which decodes an `Ok` frame from relay text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InboundFrame {
    /// One matching event for an open subscription.
    Event {
        /// The subscription id this event matched.
        subscription_id: String,
        /// The matching event, exactly as the relay sent it.
        event: Event,
    },
    /// The relay has sent every currently stored event matching this
    /// subscription; later matching events can still arrive.
    Eose {
        /// The subscription id that reached end of stored events.
        subscription_id: String,
    },
    /// The relay has closed this subscription on its own.
    Closed {
        /// The subscription id the relay closed.
        subscription_id: String,
        /// The relay's reason for closing it.
        message: String,
    },
    /// The relay's acknowledgment of one published event.
    Ok {
        /// The id of the event this acknowledges.
        event_id: EventId,
        /// Whether the relay stored the event.
        accepted: bool,
        /// The relay's human-readable reason, when it sent one.
        message: Option<String>,
    },
    /// A free-form human-readable message from the relay, unrelated to any
    /// one subscription or event.
    Notice {
        /// The relay's message text.
        message: String,
    },
}

/// JSON frame encoding or decoding failure.
///
/// Carries only the failure text; it has no public constructor and comes
/// back only from [`encode`] or [`decode`] themselves. See [`decode`]'s
/// example, which triggers one from malformed input.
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

/// Serializes one Nostr relay frame as the JSON text a relay connection
/// writes on the wire.
///
/// # Examples
///
/// ```
/// use fava_relay::{InboundFrame, OutboundFrame, decode, encode};
/// use nostr::prelude::{EventBuilder, EventId, FinalizeEvent, Keys, Kind};
///
/// let event = EventBuilder::new(Kind::TextNote, "hello")
///     .finalize(&Keys::generate())
///     .unwrap();
/// let frame = encode(&OutboundFrame::Event(event.clone())).unwrap();
/// assert!(frame.starts_with("[\"EVENT\","));
/// assert!(frame.contains(&event.id.to_string()));
///
/// assert_eq!(
///     decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"stored"]"#)
///         .unwrap(),
///     Some(InboundFrame::Ok {
///         event_id: EventId::from_byte_array([0; 32]),
///         accepted: true,
///         message: Some("stored".into()),
///     })
/// );
/// ```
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

/// Decodes one relay message. A well-formed frame of a kind this crate does
/// not handle (such as NIP-42 `AUTH`) decodes to `Ok(None)`: recognized JSON,
/// nothing to report. Text that is not even a JSON array is a decoding
/// failure, not a missing frame.
///
/// # Examples
///
/// ```
/// use fava_relay::{InboundFrame, decode};
/// use nostr::prelude::EventId;
///
/// assert_eq!(
///     decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"stored"]"#)
///         .unwrap(),
///     Some(InboundFrame::Ok {
///         event_id: EventId::from_byte_array([0; 32]),
///         accepted: true,
///         message: Some("stored".into()),
///     })
/// );
///
/// // A well-formed frame of an unhandled kind decodes to `Ok(None)`.
/// assert_eq!(decode(r#"["AUTH","challenge-string"]"#).unwrap(), None);
///
/// // Text that isn't even a JSON array is a decoding failure.
/// assert!(decode("not json").is_err());
/// ```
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
