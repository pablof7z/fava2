use super::*;
use nostr::prelude::Tag;

fn author() -> PublicKey {
    PublicKey::from_hex("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798").unwrap()
}

fn event(kind: Kind, created_at: u64, tags: impl IntoIterator<Item = Tag>) -> Event {
    EventBuilder::new(kind, "")
        .tags(tags)
        .created_at(Timestamp::from_secs(created_at))
        .finalize(author())
}

#[test]
fn a_finalized_event_has_its_id_and_no_signature() {
    let event = event(Kind::TextNote, 1, []);

    assert_eq!(event.id, event.compute_id());
    assert_eq!(event.sig, None);
    assert_eq!(event.pubkey, author());
}

#[test]
fn verify_names_what_is_wrong() {
    let mut event = event(Kind::TextNote, 1, []);
    assert_eq!(event.verify(), Err(VerifyError::Unsigned));

    event.sig = Some(Signature::from_byte_array([7; 64]));
    assert_eq!(event.verify(), Err(VerifyError::Signature));

    event.content = "changed".into();
    assert_eq!(event.verify(), Err(VerifyError::Id));
}

#[test]
fn ordinary_replaceable_coordinates_ignore_an_incidental_d_tag() {
    let old = event(Kind::Metadata, 1, [Tag::identifier("old")]);
    let new = event(Kind::Metadata, 2, [Tag::identifier("new")]);

    assert_eq!(old.coordinate(), new.coordinate());
}

#[test]
fn prepared_matching_reuses_tag_values_and_preserves_filter_bounds() {
    let event = event(
        Kind::TextNote,
        10,
        [
            Tag::hashtag("rust"),
            Tag::hashtag("nostr"),
            Tag::hashtag("rust"),
        ],
    );
    let prepared = PreparedEvent::new(&event);
    assert!(prepared.matches(&Filter::new().author(author()).hashtags(["other", "rust"])));
    assert!(
        prepared.matches(
            &Filter::new()
                .since(Timestamp::from_secs(10))
                .until(Timestamp::from_secs(10))
                .limit(0)
        )
    );
    assert!(!prepared.matches(&Filter::new().since(Timestamp::from_secs(11))));
    assert!(!prepared.matches(&Filter::new().hashtag("missing")));
    assert_eq!(
        prepared
            .tag_values()
            .map(|(_, value)| value)
            .collect::<Vec<_>>(),
        vec!["nostr", "rust"]
    );
}
