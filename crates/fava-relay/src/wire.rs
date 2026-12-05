pub use fava_primitives::wire::{ClientMessage, RelayMessage, WireError};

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
///         message: "stored".into(),
///     })
/// );
/// # }
/// ```
pub fn encode(message: &ClientMessage) -> Result<String, WireError> {
    fava_primitives::wire::encode_client_message(message)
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
///         message: "stored".into(),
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
    fava_primitives::wire::decode_relay_message(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_primitives::EventId;
    use fava_test_support::TestAccount;

    #[tokio::test]
    async fn round_trips_event_send_and_decodes_relay_answers() {
        let event = TestAccount::new("alice").note("hello", 1).await;
        let encoded = encode(&ClientMessage::Event(event.clone())).unwrap();
        assert!(encoded.starts_with("[\"EVENT\","));
        assert!(encoded.contains(&event.id.to_string()));
        assert_eq!(
            decode(r#"["OK","0000000000000000000000000000000000000000000000000000000000000000",true,"saved"]"#).unwrap(),
            Some(RelayMessage::Ok {
                event_id: EventId::from_byte_array([0; 32]),
                accepted: true,
                message: "saved".into(),
            })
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
