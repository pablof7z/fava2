use uniffi::{Lift, Lower};

use crate::{Coordinate, Event, EventId, PublicKey, RelayUrl, Signature, Timestamp, UniFfiTag};

/// Crosses `value` to Swift as a handle and back, as a record field does.
fn through_handle<T>(value: T) -> T
where
    T: Lower<UniFfiTag> + Lift<UniFfiTag, FfiType = <T as Lower<UniFfiTag>>::FfiType>,
{
    T::try_lift(T::lower(value)).unwrap()
}

#[test]
fn keys_ids_and_signatures_are_objects_built_from_hex() {
    let key = PublicKey::uniffi_from_hex("ab".repeat(32)).unwrap();

    assert_eq!(key, PublicKey::from_byte_array([0xab; 32]));
    assert_eq!(key.uniffi_to_hex(), "ab".repeat(32));
    assert_eq!(through_handle(key), key);
    assert_eq!(
        EventId::uniffi_from_hex("ab".repeat(32)).unwrap(),
        EventId::from_byte_array([0xab; 32])
    );
    assert_eq!(
        Signature::uniffi_from_hex("cd".repeat(64)).unwrap(),
        Signature::from_byte_array([0xcd; 64])
    );
}

#[test]
fn text_that_is_not_the_right_hex_throws_instead_of_crossing() {
    assert!(PublicKey::uniffi_from_hex("zz".to_owned()).is_err());
    assert!(PublicKey::uniffi_from_hex("ab".repeat(31)).is_err());
    assert!(Signature::uniffi_from_hex("ab".repeat(32)).is_err());
}

#[test]
fn a_relay_url_is_an_object_that_keeps_the_text_it_was_written_with() {
    let url = RelayUrl::uniffi_parse("wss://relay.example/path".to_owned()).unwrap();

    assert_eq!(url.uniffi_as_str(), "wss://relay.example/path");
    assert_eq!(through_handle(url.clone()), url);
    assert!(RelayUrl::uniffi_parse("https://relay.example".to_owned()).is_err());
}

#[test]
fn a_record_carries_a_key_by_value() {
    let coordinate = Coordinate {
        kind: 30023,
        public_key: PublicKey::from_byte_array([1; 32]),
        identifier: "post".to_owned(),
    };

    let buffer = <Coordinate as Lower<UniFfiTag>>::lower_into_rust_buffer(coordinate.clone());
    let lifted = <Coordinate as Lift<UniFfiTag>>::try_lift_from_rust_buffer(buffer).unwrap();
    assert_eq!(lifted, coordinate);
}

#[test]
fn a_timestamp_crosses_as_whole_seconds() {
    let lowered = <Timestamp as Lower<UniFfiTag>>::lower(Timestamp::from_secs(1_700_000_000));

    assert_eq!(
        <u64 as Lift<UniFfiTag>>::try_lift(lowered).unwrap(),
        1_700_000_000
    );
}

#[test]
fn event_json_preserves_fields_without_verifying_the_event() {
    let text = serde_json::json!({
        "id": "00".repeat(32),
        "pubkey": "ab".repeat(32),
        "created_at": 10,
        "kind": 9,
        "tags": [["h", "group"]],
        "content": "Hi \\there\nfriend",
        "sig": null,
    });
    let event = Event::uniffi_from_json(text.to_string()).unwrap();
    assert!(event.verify().is_err());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&event.uniffi_json()).unwrap(),
        text
    );
    assert!(Event::uniffi_from_json("{\"id\":\"invalid\"}".into()).is_err());
}
