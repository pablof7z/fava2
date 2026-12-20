//! Bidirectional NIP-01 (and NIP-42 `AUTH`) wire framing.

use std::fmt;

use serde::ser::{SerializeSeq, Serializer};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::{Event, EventId, FilterSnapshot};

/// A NIP-01 message sent from a client to a relay.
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

/// A NIP-01 message sent from a relay to a client.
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
        /// Whether the relay accepted the event.
        accepted: bool,
        /// The relay's human-readable reason (may be empty).
        message: String,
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

/// Wire JSON frame encoding or decoding failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    /// The frame text is not valid JSON.
    MalformedJson(String),
    /// The JSON frame is valid JSON but not an array.
    NotAnArray,
    /// The JSON array has no elements.
    EmptyFrame,
    /// The first element of the JSON array is not a string message type.
    InvalidMessageType,
    /// The client message type is not recognized.
    UnknownMessageType(String),
    /// A required positional field is missing from the frame.
    MissingField {
        /// The NIP-01 message type verb.
        message_type: &'static str,
        /// The 0-based JSON array index of the missing field.
        index: usize,
    },
    /// A positional field could not be decoded as its expected type.
    InvalidField {
        /// The NIP-01 message type verb.
        message_type: &'static str,
        /// The 0-based JSON array index of the invalid field.
        index: usize,
        /// Description of why decoding failed.
        detail: String,
    },
    /// A `REQ` frame carried an empty subscription id.
    EmptySubscriptionId,
    /// A `REQ` frame carried no filters.
    EmptyFilters,
    /// Serializing a message to JSON failed.
    Serialize(String),
}

impl fmt::Display for WireError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedJson(detail) => write!(formatter, "malformed JSON frame: {detail}"),
            Self::NotAnArray => formatter.write_str("wire frame must be a JSON array"),
            Self::EmptyFrame => formatter.write_str("wire frame array is empty"),
            Self::InvalidMessageType => {
                formatter.write_str("wire frame message type must be a string")
            }
            Self::UnknownMessageType(kind) => write!(formatter, "unknown message type `{kind}`"),
            Self::MissingField {
                message_type,
                index,
            } => write!(formatter, "{message_type} frame is missing field {index}"),
            Self::InvalidField {
                message_type,
                index,
                detail,
            } => write!(
                formatter,
                "{message_type} frame field {index} is invalid: {detail}"
            ),
            Self::EmptySubscriptionId => {
                formatter.write_str("REQ subscription id must not be empty")
            }
            Self::EmptyFilters => formatter.write_str("REQ frame must contain at least one filter"),
            Self::Serialize(detail) => {
                write!(formatter, "failed to serialize wire frame: {detail}")
            }
        }
    }
}

impl std::error::Error for WireError {}

/// Serializes one client message as NIP-01 JSON text.
pub fn encode_client_message(message: &ClientMessage) -> Result<String, WireError> {
    let result = match message {
        ClientMessage::Event(event) => serde_json::to_string(&("EVENT", event)),
        ClientMessage::Req {
            subscription_id,
            filters,
        } => {
            struct ReqFrame<'a> {
                subscription_id: &'a str,
                filters: &'a [FilterSnapshot],
            }
            impl Serialize for ReqFrame<'_> {
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    let mut seq = serializer.serialize_seq(Some(2 + self.filters.len()))?;
                    seq.serialize_element("REQ")?;
                    seq.serialize_element(self.subscription_id)?;
                    for filter in self.filters {
                        seq.serialize_element(filter)?;
                    }
                    seq.end()
                }
            }
            serde_json::to_string(&ReqFrame {
                subscription_id,
                filters,
            })
        }
        ClientMessage::Close { subscription_id } => {
            serde_json::to_string(&("CLOSE", subscription_id))
        }
        ClientMessage::Auth(event) => serde_json::to_string(&("AUTH", event)),
    };
    result.map_err(|error| WireError::Serialize(error.to_string()))
}

/// Decodes one client-to-relay NIP-01 JSON frame.
pub fn decode_client_message(raw: &str) -> Result<ClientMessage, WireError> {
    let (kind, values) = parse_frame(raw)?;
    match kind.as_str() {
        "EVENT" => Ok(ClientMessage::Event(decode_field(&values, "EVENT", 1)?)),
        "REQ" => {
            let subscription_id: String = decode_field(&values, "REQ", 1)?;
            if subscription_id.is_empty() {
                return Err(WireError::EmptySubscriptionId);
            }
            if values.len() < 3 {
                return Err(WireError::EmptyFilters);
            }
            let mut filters = Vec::with_capacity(values.len() - 2);
            for index in 2..values.len() {
                filters.push(decode_field(&values, "REQ", index)?);
            }
            Ok(ClientMessage::Req {
                subscription_id,
                filters,
            })
        }
        "CLOSE" => Ok(ClientMessage::Close {
            subscription_id: decode_field(&values, "CLOSE", 1)?,
        }),
        "AUTH" => Ok(ClientMessage::Auth(decode_field(&values, "AUTH", 1)?)),
        _ => Err(WireError::UnknownMessageType(kind)),
    }
}

/// Serializes one relay message as NIP-01 JSON text.
pub fn encode_relay_message(message: &RelayMessage) -> Result<String, WireError> {
    let result = match message {
        RelayMessage::Event {
            subscription_id,
            event,
        } => serde_json::to_string(&("EVENT", subscription_id, event)),
        RelayMessage::Eose { subscription_id } => serde_json::to_string(&("EOSE", subscription_id)),
        RelayMessage::Closed {
            subscription_id,
            message,
        } => serde_json::to_string(&("CLOSED", subscription_id, message)),
        RelayMessage::Ok {
            event_id,
            accepted,
            message,
        } => serde_json::to_string(&("OK", event_id, accepted, message)),
        RelayMessage::Notice { message } => serde_json::to_string(&("NOTICE", message)),
        RelayMessage::Auth { challenge } => serde_json::to_string(&("AUTH", challenge)),
    };
    result.map_err(|error| WireError::Serialize(error.to_string()))
}

/// Decodes one relay-to-client NIP-01 JSON frame.
///
/// A well-formed JSON array carrying an unrecognized message type decodes to `Ok(None)`.
pub fn decode_relay_message(raw: &str) -> Result<Option<RelayMessage>, WireError> {
    let (kind, values) = parse_frame(raw)?;
    let message = match kind.as_str() {
        "EVENT" => RelayMessage::Event {
            subscription_id: decode_field(&values, "EVENT", 1)?,
            event: decode_field(&values, "EVENT", 2)?,
        },
        "EOSE" => RelayMessage::Eose {
            subscription_id: decode_field(&values, "EOSE", 1)?,
        },
        "CLOSED" => RelayMessage::Closed {
            subscription_id: decode_field(&values, "CLOSED", 1)?,
            message: decode_field(&values, "CLOSED", 2)?,
        },
        "OK" => RelayMessage::Ok {
            event_id: decode_field(&values, "OK", 1)?,
            accepted: decode_field(&values, "OK", 2)?,
            message: decode_field(&values, "OK", 3)?,
        },
        "NOTICE" => RelayMessage::Notice {
            message: decode_field(&values, "NOTICE", 1)?,
        },
        "AUTH" => RelayMessage::Auth {
            challenge: decode_field(&values, "AUTH", 1)?,
        },
        _ => return Ok(None),
    };
    Ok(Some(message))
}

fn parse_frame(raw: &str) -> Result<(String, Vec<&RawValue>), WireError> {
    let value: &RawValue =
        serde_json::from_str(raw).map_err(|error| WireError::MalformedJson(error.to_string()))?;
    if !value.get().starts_with('[') {
        return Err(WireError::NotAnArray);
    }
    let values: Vec<&RawValue> = serde_json::from_str(value.get())
        .map_err(|error| WireError::MalformedJson(error.to_string()))?;
    let first = values.first().ok_or(WireError::EmptyFrame)?;
    let kind: String =
        serde_json::from_str(first.get()).map_err(|_| WireError::InvalidMessageType)?;
    Ok((kind, values))
}

fn decode_field<'a, T: Deserialize<'a>>(
    values: &[&'a RawValue],
    message_type: &'static str,
    index: usize,
) -> Result<T, WireError> {
    let raw = values.get(index).ok_or(WireError::MissingField {
        message_type,
        index,
    })?;
    serde_json::from_str(raw.get()).map_err(|error| WireError::InvalidField {
        message_type,
        index,
        detail: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::{KIND_TEXT_NOTE, PublicKey, SingleLetterTag, Tag, Tags, Timestamp, compute_id};

    const AUTHOR_HEX: &str = "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798";

    fn sample_event() -> Event {
        let pubkey = PublicKey::from_hex(AUTHOR_HEX).unwrap();
        let created_at = Timestamp::from_secs(1_700_000_000);
        let tags = Tags::from_list(vec![Tag::hashtag("rust")]);
        let content = "hello".to_owned();
        Event {
            id: compute_id(&pubkey, &created_at, KIND_TEXT_NOTE, &tags, &content),
            pubkey,
            created_at,
            kind: KIND_TEXT_NOTE,
            tags,
            content,
            sig: None,
        }
    }

    #[test]
    fn round_trips_every_client_message_variant() {
        let event = sample_event();
        let pubkey = PublicKey::from_hex(AUTHOR_HEX).unwrap();
        let filter_a = FilterSnapshot::new()
            .author(pubkey)
            .kind(KIND_TEXT_NOTE)
            .hashtag("rust")
            .limit(10);
        let filter_b = FilterSnapshot::new()
            .since(Timestamp::from_secs(100))
            .until(Timestamp::from_secs(200))
            .limit(0);

        let messages = [
            ClientMessage::Event(event.clone()),
            ClientMessage::Req {
                subscription_id: "sub-1".into(),
                filters: vec![filter_a, filter_b],
            },
            ClientMessage::Close {
                subscription_id: "sub-1".into(),
            },
            ClientMessage::Auth(event),
        ];

        for message in messages {
            let encoded = encode_client_message(&message).unwrap();
            let decoded = decode_client_message(&encoded).unwrap();
            assert_eq!(decoded, message);
        }
    }

    #[test]
    fn round_trips_every_relay_message_variant() {
        let event = sample_event();
        let messages = [
            RelayMessage::Event {
                subscription_id: "sub-1".into(),
                event: event.clone(),
            },
            RelayMessage::Eose {
                subscription_id: "sub-1".into(),
            },
            RelayMessage::Closed {
                subscription_id: "sub-1".into(),
                message: "auth-required: sign in".into(),
            },
            RelayMessage::Ok {
                event_id: event.id,
                accepted: true,
                message: String::new(),
            },
            RelayMessage::Ok {
                event_id: event.id,
                accepted: false,
                message: "blocked: denied".into(),
            },
            RelayMessage::Notice {
                message: "hello".into(),
            },
            RelayMessage::Auth {
                challenge: "challenge-abc".into(),
            },
        ];

        for message in messages {
            let encoded = encode_relay_message(&message).unwrap();
            let decoded = decode_relay_message(&encoded).unwrap();
            assert_eq!(decoded, Some(message));
        }
    }

    #[test]
    fn decodes_frames_with_surrounding_whitespace() {
        assert_eq!(
            decode_relay_message("  \n [ \"EOSE\" , \"sub\" ] \t ").unwrap(),
            Some(RelayMessage::Eose {
                subscription_id: "sub".into(),
            })
        );
        assert_eq!(
            decode_client_message("  [ \"CLOSE\" , \"sub\" ]  ").unwrap(),
            ClientMessage::Close {
                subscription_id: "sub".into(),
            }
        );
    }

    #[test]
    fn unknown_message_types_differ_by_direction() {
        assert_eq!(decode_relay_message(r#"["UNKNOWN","x"]"#).unwrap(), None);
        assert_eq!(
            decode_client_message(r#"["COUNT","sub",{}]"#),
            Err(WireError::UnknownMessageType("COUNT".into()))
        );
    }

    #[test]
    fn rejects_malformed_client_and_relay_frames() {
        assert!(matches!(
            decode_client_message("not json"),
            Err(WireError::MalformedJson(_))
        ));
        assert!(matches!(
            decode_relay_message("["),
            Err(WireError::MalformedJson(_))
        ));

        for non_array in ["{}", "123", "\"hello\"", "true", "null"] {
            assert_eq!(decode_client_message(non_array), Err(WireError::NotAnArray));
            assert_eq!(decode_relay_message(non_array), Err(WireError::NotAnArray));
        }

        assert_eq!(decode_client_message("[]"), Err(WireError::EmptyFrame));
        assert_eq!(decode_relay_message("[]"), Err(WireError::EmptyFrame));

        assert_eq!(
            decode_client_message("[123]"),
            Err(WireError::InvalidMessageType)
        );
        assert_eq!(
            decode_relay_message("[null]"),
            Err(WireError::InvalidMessageType)
        );

        assert_eq!(
            decode_client_message(r#"["REQ","",{}]"#),
            Err(WireError::EmptySubscriptionId)
        );
        assert_eq!(
            decode_client_message(r#"["REQ","sub"]"#),
            Err(WireError::EmptyFilters)
        );
        assert!(matches!(
            decode_client_message(r##"["REQ","sub",{"#invalid":["x"]}]"##),
            Err(WireError::InvalidField {
                message_type: "REQ",
                index: 2,
                ..
            })
        ));
        assert_eq!(
            decode_client_message(r#"["EVENT"]"#),
            Err(WireError::MissingField {
                message_type: "EVENT",
                index: 1,
            })
        );
        assert_eq!(
            decode_client_message(r#"["CLOSE"]"#),
            Err(WireError::MissingField {
                message_type: "CLOSE",
                index: 1,
            })
        );
        assert_eq!(
            decode_client_message(r#"["AUTH"]"#),
            Err(WireError::MissingField {
                message_type: "AUTH",
                index: 1,
            })
        );
        assert_eq!(
            decode_relay_message(
                r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true]"#
            ),
            Err(WireError::MissingField {
                message_type: "OK",
                index: 3,
            })
        );
        assert!(matches!(
            decode_relay_message(
                r#"["OK","0000000000000000000000000000000000000000000000000000000000000000","yes",""]"#
            ),
            Err(WireError::InvalidField {
                message_type: "OK",
                index: 2,
                ..
            })
        ));
        assert_eq!(
            decode_relay_message(r#"["AUTH"]"#),
            Err(WireError::MissingField {
                message_type: "AUTH",
                index: 1,
            })
        );
        assert!(matches!(
            decode_relay_message(r#"["AUTH",123]"#),
            Err(WireError::InvalidField {
                message_type: "AUTH",
                index: 1,
                ..
            })
        ));
    }

    #[test]
    fn req_preserves_empty_arrays_and_ignores_unknown_non_tag_filter_keys() {
        let decoded = decode_client_message(
            r##"["REQ","s1",{"ids":[],"#t":[],"limit":0,"search":"ignored","custom":123}]"##,
        )
        .unwrap();
        let ClientMessage::Req {
            subscription_id,
            filters,
        } = decoded
        else {
            panic!("expected REQ");
        };
        assert_eq!(subscription_id, "s1");
        assert_eq!(filters.len(), 1);
        assert_eq!(filters[0].ids, Some(BTreeSet::new()));
        assert_eq!(
            filters[0].generic_tags.get(&SingleLetterTag::LOWERCASE_T),
            Some(&BTreeSet::new())
        );
        assert_eq!(filters[0].limit, Some(0));
        assert!(filters[0].matches_nothing());
    }
}
