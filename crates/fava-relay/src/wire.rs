use std::fmt;

use fava_primitives::{Event, EventId, FilterSnapshot};
use serde_json::{Value as JsonValue, json, value::RawValue};

/// A NIP-01 message we send to a relay.
///
/// `fava_relay::Relay` builds these for its own wire traffic; see
/// [`encode`]'s example, which encodes one directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    /// A signed event to publish, written as NIP-01 `["EVENT", <event>]`.
    Event(Event),
    /// Opens or replaces one subscription's filters, written as NIP-01
    /// `["REQ", <subscription_id>, <filters...>]`.
    Req {
        /// The subscription id this REQ opens or replaces.
        subscription_id: String,
        /// The filters requested under `subscription_id`.
        filters: Vec<FilterSnapshot>,
    },
    /// Ends one subscription, written as NIP-01 `["CLOSE", <subscription_id>]`.
    Close {
        /// The subscription id to close.
        subscription_id: String,
    },
    /// A signed NIP-42 authentication event, written as `["AUTH", <event>]`.
    Auth(Event),
}

/// A NIP-01 message a relay sends us.
///
/// See [`decode`]'s example, which decodes an `Ok` message from relay text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayMessage {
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
    /// A NIP-42 authentication challenge from the relay.
    Auth {
        /// The challenge string sent by the relay.
        challenge: String,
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

/// Serializes one client message as the JSON text a relay connection
/// writes on the wire.
///
/// # Examples
///
/// ```
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// use fava_relay::{RelayMessage, ClientMessage, decode, encode};
/// use fava_test_support::TestAccount;
/// use fava_primitives::EventId;
///
/// let event = TestAccount::new("alice").note("hello", 1).await;
/// let text = encode(&ClientMessage::Event(event.clone())).unwrap();
/// assert!(text.starts_with("[\"EVENT\","));
/// assert!(text.contains(&event.id.to_string()));
///
/// assert_eq!(
///     decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"stored"]"#)
///         .unwrap(),
///     Some(RelayMessage::Ok {
///         event_id: EventId::from_byte_array([0; 32]),
///         accepted: true,
///         message: Some("stored".into()),
///     })
/// );
/// # }
/// ```
pub fn encode(message: &ClientMessage) -> Result<String, WireError> {
    let value = match message {
        ClientMessage::Event(event) => json!(["EVENT", event]),
        ClientMessage::Req {
            subscription_id,
            filters,
        } => {
            let mut array = vec![
                JsonValue::String("REQ".into()),
                JsonValue::String(subscription_id.clone()),
            ];
            array.extend(
                filters
                    .iter()
                    .map(|filter| serde_json::to_value(filter).expect("filter serializes")),
            );
            JsonValue::Array(array)
        }
        ClientMessage::Close { subscription_id } => json!(["CLOSE", subscription_id]),
        ClientMessage::Auth(event) => json!(["AUTH", event]),
    };
    serde_json::to_string(&value).map_err(|error| WireError::new(error.to_string()))
}

/// Decodes one relay message. A well-formed message of a kind this crate does
/// not handle decodes to `Ok(None)`: recognized JSON, nothing to report. Text
/// that is not even a JSON array is a decoding failure, not a missing message.
///
/// # Examples
///
/// ```
/// use fava_relay::{RelayMessage, decode};
/// use fava_primitives::EventId;
///
/// assert_eq!(
///     decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"stored"]"#)
///         .unwrap(),
///     Some(RelayMessage::Ok {
///         event_id: EventId::from_byte_array([0; 32]),
///         accepted: true,
///         message: Some("stored".into()),
///     })
/// );
///
/// assert_eq!(
///     decode(r#"["AUTH","challenge-string"]"#).unwrap(),
///     Some(RelayMessage::Auth {
///         challenge: "challenge-string".into(),
///     })
/// );
///
/// // A well-formed message of an unhandled kind decodes to `Ok(None)`.
/// assert_eq!(decode(r#"["UNKNOWN","x"]"#).unwrap(), None);
///
/// // Text that isn't even a JSON array is a decoding failure.
/// assert!(decode("not json").is_err());
/// ```
pub fn decode(text: &str) -> Result<Option<RelayMessage>, WireError> {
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
    let message = match kind.as_str() {
        "EVENT" => RelayMessage::Event {
            subscription_id: string(1)?,
            event: serde_json::from_str(
                values
                    .get(2)
                    .ok_or_else(|| WireError::new("EVENT is missing event"))?
                    .get(),
            )
            .map_err(|error| WireError::new(error.to_string()))?,
        },
        "EOSE" => RelayMessage::Eose {
            subscription_id: string(1)?,
        },
        "CLOSED" => RelayMessage::Closed {
            subscription_id: string(1)?,
            message: string(2)?,
        },
        "OK" => RelayMessage::Ok {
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
        "NOTICE" => RelayMessage::Notice {
            message: string(1)?,
        },
        "AUTH" => RelayMessage::Auth {
            challenge: string(1)?,
        },
        _ => return Ok(None),
    };
    Ok(Some(message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_test_support::TestAccount;

    #[tokio::test]
    async fn round_trips_event_send_and_decodes_relay_answers() {
        let event = TestAccount::new("alice").note("hello", 1).await;
        let encoded = encode(&ClientMessage::Event(event.clone())).unwrap();
        assert!(encoded.starts_with("[\"EVENT\","));
        assert!(encoded.contains(&event.id.to_string()));
        assert_eq!(
            decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"saved"]"#).unwrap(),
            Some(RelayMessage::Ok { event_id: EventId::from_byte_array([0; 32]), accepted: true, message: Some("saved".into()) })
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

    #[tokio::test]
    async fn encodes_and_decodes_auth_frames() {
        let event = TestAccount::new("alice").note("auth", 1).await;
        let encoded = encode(&ClientMessage::Auth(event.clone())).unwrap();
        assert!(encoded.starts_with("[\"AUTH\","));
        assert!(encoded.contains(&event.id.to_string()));

        assert_eq!(
            decode(r#"["AUTH","challenge-123"]"#).unwrap(),
            Some(RelayMessage::Auth {
                challenge: "challenge-123".into(),
            })
        );
        assert!(decode(r#"["AUTH"]"#).is_err());
        assert!(decode(r#"["AUTH",123]"#).is_err());
        assert_eq!(decode(r#"["UNKNOWN","x"]"#).unwrap(), None);
    }
}
