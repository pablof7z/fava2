use uniffi::{Lift, Lower};

use crate::{EventId, PublicKey, RelayUrl, Signature, Timestamp, UniFfiTag};

/// Crosses `value` to Swift as its text and back.
fn through_text<T>(text: &str) -> uniffi::Result<T>
where
    T: Lift<UniFfiTag, FfiType = <String as Lower<UniFfiTag>>::FfiType>,
{
    T::try_lift(<String as Lower<UniFfiTag>>::lower(text.to_owned()))
}

#[test]
fn keys_ids_and_signatures_cross_as_lowercase_hex() {
    let key = PublicKey::from_byte_array([0xab; 32]);
    let lowered = <PublicKey as Lower<UniFfiTag>>::lower(key);
    let text = <String as Lift<UniFfiTag>>::try_lift(lowered).unwrap();

    assert_eq!(text, "ab".repeat(32));
    assert_eq!(through_text::<PublicKey>(&text).unwrap(), key);
    assert_eq!(
        through_text::<EventId>(&text).unwrap(),
        EventId::from_byte_array([0xab; 32])
    );
    assert_eq!(
        through_text::<Signature>(&"cd".repeat(64)).unwrap(),
        Signature::from_byte_array([0xcd; 64])
    );
}

#[test]
fn text_that_is_not_the_right_hex_is_refused() {
    assert!(through_text::<PublicKey>("zz").is_err());
    assert!(through_text::<PublicKey>(&"ab".repeat(31)).is_err());
    assert!(through_text::<Signature>(&"ab".repeat(32)).is_err());
}

#[test]
fn a_relay_url_crosses_as_the_text_it_was_written_with() {
    let url = through_text::<RelayUrl>("wss://relay.example/path").unwrap();

    assert_eq!(url.as_str(), "wss://relay.example/path");
    assert!(through_text::<RelayUrl>("https://relay.example").is_err());
}

#[test]
fn a_timestamp_crosses_as_whole_seconds() {
    let lowered = <Timestamp as Lower<UniFfiTag>>::lower(Timestamp::from_secs(1_700_000_000));

    assert_eq!(
        <u64 as Lift<UniFfiTag>>::try_lift(lowered).unwrap(),
        1_700_000_000
    );
}
