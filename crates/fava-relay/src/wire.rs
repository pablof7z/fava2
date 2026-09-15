//! NIP-01 frames and their JSON text, plus NIP-42 AUTH and NIP-45 COUNT.

use nostr::prelude::{Event, EventId, Filter};
use serde_json::{Value as JsonValue, json, value::RawValue};

/// A frame fava writes to a relay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundFrame {
    Req {
        subscription_id: String,
        filters: Vec<Filter>,
    },
    Count {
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

/// A frame a relay sends.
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
    Notice {
        message: String,
    },
    Count {
        subscription_id: String,
        count: u64,
        approximate: bool,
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

fn with_filters(kind: &str, subscription_id: &str, filters: &[Filter]) -> JsonValue {
    let mut values = vec![
        JsonValue::String(kind.into()),
        JsonValue::String(subscription_id.into()),
    ];
    values.extend(filters.iter().map(|filter| {
        let mut filter = filter.clone();
        filter.search = None;
        serde_json::to_value(&filter).expect("nostr filter serializes")
    }));
    JsonValue::Array(values)
}

pub fn encode(frame: &OutboundFrame) -> Result<String, WireError> {
    let value = match frame {
        OutboundFrame::Req {
            subscription_id,
            filters,
        } => with_filters("REQ", subscription_id, filters),
        OutboundFrame::Count {
            subscription_id,
            filters,
        } => with_filters("COUNT", subscription_id, filters),
        OutboundFrame::Event { event } => json!(["EVENT", event]),
        OutboundFrame::Close { subscription_id } => json!(["CLOSE", subscription_id]),
        OutboundFrame::Auth { event } => json!(["AUTH", event]),
    };
    serde_json::to_string(&value).map_err(|error| WireError::new(error.to_string()))
}

/// Reads one relay message. A well-formed message of a type fava does not
/// handle gives `Ok(None)`: it is ignored, not treated as a broken connection.
pub fn decode(text: &str) -> Result<Option<InboundFrame>, WireError> {
    let values: Vec<&RawValue> =
        serde_json::from_str(text).map_err(|error| WireError::new(error.to_string()))?;
    let kind: String = values
        .first()
        .and_then(|raw| serde_json::from_str(raw.get()).ok())
        .ok_or_else(|| WireError::new("frame has no string kind"))?;
    let string = |index: usize| -> Result<String, WireError> {
        serde_json::from_str(
            values
                .get(index)
                .ok_or_else(|| {
                    WireError::new(format!("{kind} frame field {index} is not a string"))
                })?
                .get(),
        )
        .map_err(|_| WireError::new(format!("{kind} frame field {index} is not a string")))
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
                    .ok_or_else(|| WireError::new("OK accepted field is not a bool"))?
                    .get(),
            )
            .map_err(|_| WireError::new("OK accepted field is not a bool"))?,
            message: match values.get(3) {
                None => None,
                Some(raw) => Some(
                    serde_json::from_str(raw.get())
                        .map_err(|_| WireError::new("OK frame field 3 is not a string"))?,
                ),
            },
        },
        "AUTH" => InboundFrame::Auth {
            challenge: string(1)?,
        },
        "NOTICE" => InboundFrame::Notice {
            message: string(1)?,
        },
        "COUNT" => {
            let answer: JsonValue = serde_json::from_str(
                values
                    .get(2)
                    .ok_or_else(|| WireError::new("COUNT is missing its answer"))?
                    .get(),
            )
            .map_err(|error| WireError::new(error.to_string()))?;
            InboundFrame::Count {
                subscription_id: string(1)?,
                count: answer
                    .get("count")
                    .and_then(JsonValue::as_u64)
                    .ok_or_else(|| WireError::new("COUNT answer has no count"))?,
                approximate: answer
                    .get("approximate")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false),
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(frame))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_frame_decodes_subscription_and_event_directly() {
        use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind};
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "hello world")
            .finalize(&keys)
            .unwrap();
        let text = format!(
            r#"["EVENT","mysub",{}]"#,
            serde_json::to_string(&event).unwrap()
        );
        assert_eq!(
            decode(&text).unwrap(),
            Some(InboundFrame::Event {
                subscription_id: "mysub".to_owned(),
                event,
            })
        );
    }

    #[test]
    fn notice_count_and_unknown_messages_decode() {
        assert_eq!(
            decode(r#"["NOTICE","rate limited"]"#).unwrap(),
            Some(InboundFrame::Notice {
                message: "rate limited".into()
            })
        );
        assert_eq!(
            decode(r#"["COUNT","c1",{"count":12}]"#).unwrap(),
            Some(InboundFrame::Count {
                subscription_id: "c1".into(),
                count: 12,
                approximate: false,
            })
        );
        assert_eq!(
            decode(r#"["COUNT","c1",{"count":3,"approximate":true}]"#).unwrap(),
            Some(InboundFrame::Count {
                subscription_id: "c1".into(),
                count: 3,
                approximate: true,
            })
        );
        assert_eq!(decode(r#"["NEG-MSG","n1","abcd"]"#).unwrap(), None);
        assert!(decode("not json").is_err());
    }

    #[test]
    fn count_requests_encode_like_reqs() {
        let text = encode(&OutboundFrame::Count {
            subscription_id: "c1".into(),
            filters: vec![Filter::new().kind(nostr::prelude::Kind::Reaction)],
        })
        .unwrap();
        assert_eq!(text, r#"["COUNT","c1",{"kinds":[7]}]"#);
    }
}
