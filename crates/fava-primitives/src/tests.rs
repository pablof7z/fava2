use std::collections::HashSet;

use super::*;

const AUTHOR_HEX: &str = "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798";

fn author() -> PublicKey {
    PublicKey::from_hex(AUTHOR_HEX).unwrap()
}

fn event(kind: Kind, created_at: u64, tags: impl IntoIterator<Item = Tag>) -> Event {
    EventBuilder::new(kind, "")
        .tags(tags)
        .created_at(Timestamp::from_secs(created_at))
        .finalize(author())
}

fn tag(values: &[&str]) -> Tag {
    Tag::parse(values.iter().copied()).unwrap()
}

// Events, ids and the corpus.

#[test]
fn a_finalized_event_has_its_id_and_no_signature() {
    let event = event(Kind::TEXT_NOTE, 1, []);

    assert_eq!(event.id, event.compute_id());
    assert_eq!(event.sig, None);
    assert_eq!(event.pubkey, author());
}

#[test]
fn verify_names_a_missing_signature_and_a_changed_event() {
    let mut event = event(Kind::TEXT_NOTE, 1, []);
    assert_eq!(event.verify(), Err(VerifyError::Unsigned));

    event.content = "changed".into();
    assert_eq!(event.verify(), Err(VerifyError::Id));
}

#[test]
fn the_id_hashes_the_nip01_serialization_with_json_escapes() {
    let event = EventBuilder::new(Kind::TEXT_NOTE, "a\"b\\c\nd é😀")
        .tag(tag(&["t", "x"]))
        .created_at(Timestamp::from_secs(1_700_000_000))
        .finalize(author());

    let serialized = serde_json::to_string(&(
        0u8,
        &event.pubkey,
        &event.created_at,
        &event.kind,
        &event.tags,
        &event.content,
    ))
    .unwrap();
    assert_eq!(
        serialized,
        format!("[0,\"{AUTHOR_HEX}\",1700000000,1,[[\"t\",\"x\"]],\"a\\\"b\\\\c\\nd é😀\"]")
    );
    // SHA-256 of that exact text, computed outside this crate.
    assert_eq!(
        event.id.to_hex(),
        "8524b19537f6a833a94f540f552e1478574d37e4aeb005860d27cd818d0367d3"
    );
}

/// Events as relays served them, one per line, each with its own id.
const CORPUS: &str = include_str!("../tests/corpus.jsonl");

#[test]
fn every_corpus_event_hashes_to_its_own_id_and_round_trips() {
    let mut count = 0;
    for line in CORPUS.lines().filter(|line| !line.trim().is_empty()) {
        let event: Event = serde_json::from_str(line).unwrap();
        assert_eq!(event.compute_id(), event.id, "{line}");
        assert!(event.sig.is_some());
        let original: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_value(&event).unwrap(), original, "{line}");
        count += 1;
    }
    assert!(count >= 20, "the corpus holds {count} events");
}

// Hex values.

#[test]
fn hex_accepts_either_case_and_writes_lowercase() {
    let upper = AUTHOR_HEX.to_uppercase();

    assert_eq!(PublicKey::from_hex(&upper).unwrap(), author());
    assert_eq!(author().to_hex(), AUTHOR_HEX);
    assert_eq!(author().to_string(), AUTHOR_HEX);
    assert_eq!(
        format!("{:?}", author()),
        format!("PublicKey({AUTHOR_HEX})")
    );
}

#[test]
fn hex_rejects_the_wrong_length_and_non_digits() {
    assert!(PublicKey::from_hex("").is_err());
    assert!(PublicKey::from_hex(&AUTHOR_HEX[1..]).is_err());
    assert!(PublicKey::from_hex(&format!("{AUTHOR_HEX}00")).is_err());
    assert!(PublicKey::from_hex(&format!("g{}", &AUTHOR_HEX[1..])).is_err());
    assert!(PublicKey::from_hex(&format!("é{}", &AUTHOR_HEX[2..])).is_err());
    assert!(EventId::from_hex(&"0".repeat(63)).is_err());
    assert!(Signature::from_hex(&"0".repeat(64)).is_err());
    assert!(Signature::from_hex(&"0".repeat(128)).is_ok());
}

#[test]
fn hex_values_serialize_as_json_strings() {
    let json = serde_json::to_string(&author()).unwrap();

    assert_eq!(json, format!("\"{AUTHOR_HEX}\""));
    assert_eq!(serde_json::from_str::<PublicKey>(&json).unwrap(), author());
    assert!(serde_json::from_str::<PublicKey>("\"abcd\"").is_err());
}

// Deviation: hex only (assumption A9). npub is an app's input and display form.

#[test]
fn a_public_key_from_text_is_hex_only() {
    let npub = author().to_npub();

    assert!(npub.starts_with("npub1"));
    assert!(
        "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg"
            .parse::<PublicKey>()
            .is_err()
    );
    assert!(npub.parse::<PublicKey>().is_err());
    assert_eq!(AUTHOR_HEX.parse::<PublicKey>().unwrap(), author());
    assert_eq!(PublicKey::from_npub(&npub).unwrap(), author());
}

#[test]
fn p_tags_with_an_npub_value_name_no_public_key() {
    let hex = tag(&["p", AUTHOR_HEX]);
    let npub = tag(&["p", &author().to_npub()]);
    let tags = Tags::from_list(vec![npub, hex, tag(&["p"])]);

    assert_eq!(tags.public_keys().collect::<Vec<_>>(), vec![author()]);
}

#[test]
fn npub_and_nsec_match_the_nip19_examples() {
    let key =
        PublicKey::from_hex("7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e")
            .unwrap();
    assert_eq!(
        key.to_npub(),
        "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg"
    );
    assert_eq!(PublicKey::from_npub(&key.to_npub()).unwrap(), key);

    let secret =
        PublicKey::from_hex("67dea2ed018072d675f5415ecfaed7d2597555e202d85b3d65ea4e58d2d92ffa")
            .unwrap()
            .to_bytes();
    let nsec = encode_nsec(&secret);
    assert_eq!(
        nsec,
        "nsec1vl029mgpspedva04g90vltkh6fvh240zqtv9k0t9af8935ke9laqsnlfe5"
    );
    assert_eq!(decode_nsec(&nsec).unwrap(), secret);
}

#[test]
fn npub_and_nsec_refuse_each_other_and_damaged_text() {
    let npub = author().to_npub();
    let nsec = encode_nsec(&[7; 32]);

    assert!(PublicKey::from_npub(&nsec).is_err());
    assert!(decode_nsec(&npub).is_err());
    assert!(PublicKey::from_npub(&npub[..npub.len() - 1]).is_err());
    assert!(PublicKey::from_npub("").is_err());
}

// Kinds.

#[test]
fn replaceable_ephemeral_and_addressable_ranges() {
    for replaceable in [0, 3, 10_000, 10_002, 19_999] {
        assert!(Kind::from(replaceable).is_replaceable(), "{replaceable}");
    }
    for ordinary in [1, 2, 4, 5, 7, 9_999, 20_000, 30_000] {
        assert!(!Kind::from(ordinary).is_replaceable(), "{ordinary}");
    }
    assert!(Kind::from(20_000).is_ephemeral());
    assert!(Kind::from(29_999).is_ephemeral());
    assert!(!Kind::from(30_000).is_ephemeral());
    assert!(Kind::from(30_000).is_addressable());
    assert!(Kind::from(39_999).is_addressable());
    assert!(!Kind::from(40_000).is_addressable());
}

// Deviation: kind 41 is not replaceable (assumption A8).
#[test]
fn kind_41_is_not_replaceable() {
    let kind = Kind::from(41);

    assert!(!kind.is_replaceable());
    assert!(!kind.is_addressable());
    assert_eq!(event(kind, 1, []).coordinate(), None);
}

#[test]
fn kinds_are_numbers_everywhere() {
    assert_eq!(Kind::from(1), Kind::TEXT_NOTE);
    assert_eq!(Kind::from(10_002), Kind::RELAY_LIST);
    assert_eq!(Kind::METADATA.as_u16(), 0);
    assert_eq!(serde_json::to_string(&Kind::from(65_535)).unwrap(), "65535");
    assert_eq!(
        serde_json::from_str::<Kind>("3").unwrap(),
        Kind::CONTACT_LIST
    );
    assert!(serde_json::from_str::<Kind>("65536").is_err());
    assert!(serde_json::from_str::<Kind>("-1").is_err());
    assert_eq!("5".parse::<Kind>().unwrap(), Kind::EVENT_DELETION);
    assert!("65536".parse::<Kind>().is_err());
    assert!("x".parse::<Kind>().is_err());
    assert_eq!(Kind::from(7).to_string(), "7");
}

#[test]
fn ordinary_replaceable_coordinates_ignore_an_incidental_d_tag() {
    let old = event(Kind::METADATA, 1, [Tag::identifier("old")]);
    let new = event(Kind::METADATA, 2, [Tag::identifier("new")]);

    assert_eq!(old.coordinate(), new.coordinate());
}

#[test]
fn an_addressable_event_is_addressed_by_its_first_d_tag() {
    let addressable = event(
        Kind::from(30_023),
        1,
        [tag(&["d", "first"]), tag(&["d", "second"])],
    );
    let without = event(Kind::from(30_023), 1, []);

    assert_eq!(addressable.coordinate().unwrap().identifier, "first");
    assert_eq!(without.coordinate().unwrap().identifier, "");
    assert_eq!(event(Kind::TEXT_NOTE, 1, []).coordinate(), None);
}

// Timestamps.

#[test]
fn timestamps_are_whole_seconds() {
    let time = Timestamp::from_secs(1_700_000_000);

    assert_eq!(time.as_secs(), 1_700_000_000);
    assert_eq!(time.to_string(), "1700000000");
    assert_eq!("1700000000".parse::<Timestamp>().unwrap(), time);
    assert!("-1".parse::<Timestamp>().is_err());
    assert!("1.5".parse::<Timestamp>().is_err());
    assert_eq!(serde_json::to_string(&time).unwrap(), "1700000000");
    assert!(Timestamp::now() > Timestamp::from_secs(1_700_000_000));
    assert_eq!(Timestamp::zero(), Timestamp::default());
}

// Tags.

#[test]
fn an_empty_tag_does_not_parse() {
    assert!(Tag::parse(Vec::<String>::new()).is_err());
    assert!(serde_json::from_str::<Tag>("[]").is_err());
    assert!(serde_json::from_str::<Tags>("[[\"t\",\"a\"],[]]").is_err());
    assert_eq!(tag(&["alone"]).content(), None);
    assert_eq!(tag(&["alone"]).kind(), "alone");
}

#[test]
fn a_tag_keeps_every_element_including_empty_ones() {
    let parsed = tag(&["r", "wss://a.example", ""]);

    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed.as_slice(), ["r", "wss://a.example", ""]);
    assert_eq!(parsed.content(), Some("wss://a.example"));
    assert_eq!(parsed[2], "");
    assert_eq!(
        serde_json::to_string(&parsed).unwrap(),
        "[\"r\",\"wss://a.example\",\"\"]"
    );
    assert_eq!(Tag::custom("r", ["wss://a.example", ""]), parsed);
}

#[test]
fn a_hashtag_is_lowercased_and_other_tags_are_not() {
    assert_eq!(Tag::hashtag("NoStr"), tag(&["t", "nostr"]));
    assert_eq!(Tag::custom("t", ["NoStr"]), tag(&["t", "NoStr"]));
}

#[test]
fn tag_builders_write_the_nip01_shapes() {
    let id = EventId::from_hex(&"ab".repeat(32)).unwrap();
    let coordinate = Coordinate::new(Kind::from(30_023), author()).identifier("slug");
    let relay: RelayUrl = "wss://r.example".parse().unwrap();

    assert_eq!(Tag::event(id), tag(&["e", &"ab".repeat(32)]));
    assert_eq!(Tag::public_key(author()), tag(&["p", AUTHOR_HEX]));
    assert_eq!(Tag::identifier("x"), tag(&["d", "x"]));
    assert_eq!(
        Tag::expiration(Timestamp::from_secs(9)),
        tag(&["expiration", "9"])
    );
    assert_eq!(
        Tag::coordinate(&coordinate, Some(&relay)),
        tag(&["a", &format!("30023:{AUTHOR_HEX}:slug"), "wss://r.example"])
    );
    assert_eq!(
        Tag::coordinate(&coordinate, None),
        tag(&["a", &format!("30023:{AUTHOR_HEX}:slug")])
    );
}

#[test]
fn tags_read_the_first_d_and_expiration_tags() {
    let tags = Tags::from_list(vec![
        tag(&["d", "first"]),
        tag(&["d", "second"]),
        tag(&["expiration", "20"]),
        tag(&["expiration", "30"]),
    ]);

    assert_eq!(tags.identifier().as_deref(), Some("first"));
    assert_eq!(tags.expiration(), Some(Timestamp::from_secs(20)));
}

#[test]
fn a_d_tag_without_a_value_or_a_bad_expiration_reads_as_absent() {
    assert_eq!(
        Tags::from_list(vec![tag(&["d"]), tag(&["d", "later"])]).identifier(),
        None
    );
    assert_eq!(
        Tags::from_list(vec![tag(&["d", ""])])
            .identifier()
            .as_deref(),
        Some("")
    );
    assert_eq!(
        Tags::from_list(vec![tag(&["expiration", "soon"])]).expiration(),
        None
    );
    assert_eq!(
        Tags::from_list(vec![tag(&["expiration"])]).expiration(),
        None
    );
    assert_eq!(Tags::new().identifier(), None);
}

#[test]
fn tags_extract_only_well_formed_references() {
    let id = EventId::from_hex(&"cd".repeat(32)).unwrap();
    let tags = Tags::from_list(vec![
        tag(&["e", &id.to_hex(), "wss://hint.example"]),
        tag(&["e", "not hex"]),
        tag(&["p", AUTHOR_HEX, "wss://hint.example"]),
        tag(&["P", AUTHOR_HEX]),
        tag(&["t", "one"]),
        tag(&["t", "two"]),
    ]);

    assert_eq!(tags.event_ids().collect::<Vec<_>>(), vec![id]);
    assert_eq!(tags.public_keys().collect::<Vec<_>>(), vec![author()]);
    assert_eq!(tags.hashtags().collect::<Vec<_>>(), vec!["one", "two"]);
}

#[test]
fn single_letter_tags_are_one_ascii_letter() {
    assert_eq!(
        "a".parse::<SingleLetterTag>().unwrap(),
        SingleLetterTag::LOWERCASE_A
    );
    assert_eq!(
        "T".parse::<SingleLetterTag>().unwrap(),
        SingleLetterTag::UPPERCASE_T
    );
    for bad in ["", "ab", "1", "é", "-", " "] {
        assert!(bad.parse::<SingleLetterTag>().is_err(), "{bad:?}");
    }
    assert_eq!(
        tag(&["t", "x"]).single_letter_tag(),
        Some(SingleLetterTag::LOWERCASE_T)
    );
    assert_eq!(tag(&["tt", "x"]).single_letter_tag(), None);
    assert_eq!(tag(&["-"]).single_letter_tag(), None);
    assert_eq!(SingleLetterTag::LOWERCASE_E.to_string(), "e");
}

#[test]
fn single_letter_tags_order_by_letter_then_case() {
    let mut letters = vec![
        SingleLetterTag::LOWERCASE_T,
        SingleLetterTag::UPPERCASE_A,
        SingleLetterTag::LOWERCASE_A,
        SingleLetterTag::UPPERCASE_T,
    ];
    letters.sort();

    assert_eq!(
        letters,
        vec![
            SingleLetterTag::LOWERCASE_A,
            SingleLetterTag::UPPERCASE_A,
            SingleLetterTag::LOWERCASE_T,
            SingleLetterTag::UPPERCASE_T
        ]
    );
}

// Deviation: coordinates split into at most three parts (assumption A7).

#[test]
fn a_coordinate_identifier_may_contain_colons() {
    let text = format!("30023:{AUTHOR_HEX}:a:b:c");
    let coordinate: Coordinate = text.parse().unwrap();

    assert_eq!(coordinate.kind, Kind::from(30_023));
    assert_eq!(coordinate.public_key, author());
    assert_eq!(coordinate.identifier, "a:b:c");
    assert_eq!(coordinate.to_string(), text);
}

#[test]
fn a_coordinate_may_have_an_empty_identifier_and_needs_all_three_parts() {
    let empty: Coordinate = format!("0:{AUTHOR_HEX}:").parse().unwrap();

    assert_eq!(empty, Coordinate::new(Kind::METADATA, author()));
    assert_eq!(empty.to_string(), format!("0:{AUTHOR_HEX}:"));
    assert!(format!("0:{AUTHOR_HEX}").parse::<Coordinate>().is_err());
    assert!("0".parse::<Coordinate>().is_err());
    assert!(
        format!("70000:{AUTHOR_HEX}:d")
            .parse::<Coordinate>()
            .is_err()
    );
    assert!(format!("x:{AUTHOR_HEX}:d").parse::<Coordinate>().is_err());
    assert!("1:short:d".parse::<Coordinate>().is_err());
    assert!(
        format!("1:{}:d", author().to_npub())
            .parse::<Coordinate>()
            .is_err()
    );
}

#[test]
fn a_tags_with_colon_identifiers_are_read_whole() {
    let tags = Tags::from_list(vec![
        tag(&["a", &format!("30023:{AUTHOR_HEX}:one:two")]),
        tag(&["a", "garbage"]),
    ]);

    let coordinates = tags.coordinates().collect::<Vec<_>>();

    assert_eq!(coordinates.len(), 1);
    assert_eq!(coordinates[0].identifier, "one:two");
}

// Relay URLs.

#[test]
fn a_relay_url_is_ws_or_wss() {
    for good in [
        "ws://127.0.0.1:7777",
        "wss://relay.example",
        "wss://relay.example/path/to/relay",
        "ws://localhost:8080/",
        "wss://relay.example?x=1",
    ] {
        assert!(RelayUrl::parse(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "relay.example",
        "https://relay.example",
        "http://relay.example",
        "ftp://relay.example",
        "wss://",
        "wss://relay.example wss://other.example",
        "wss://relay.example/?next=wss://other.example",
    ] {
        assert!(RelayUrl::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_relay_url_with_and_without_the_trailing_slash_is_one_relay_that_keeps_its_spelling() {
    let bare = RelayUrl::parse("wss://a.example").unwrap();
    let slash = RelayUrl::parse("wss://a.example/").unwrap();

    assert_eq!(bare, slash);
    assert_eq!(bare.cmp(&slash), std::cmp::Ordering::Equal);
    assert_eq!(HashSet::from([bare.clone(), slash.clone()]).len(), 1);
    assert_eq!(bare.as_str(), "wss://a.example");
    assert_eq!(slash.as_str(), "wss://a.example/");
    assert_eq!(bare.to_string(), "wss://a.example");
    assert_eq!(format!("{slash:?}"), "RelayUrl(\"wss://a.example/\")");
    assert_ne!(bare, RelayUrl::parse("ws://a.example").unwrap());
    assert_ne!(bare, RelayUrl::parse("wss://a.example:444").unwrap());
    assert_ne!(bare, RelayUrl::parse("wss://a.example/x").unwrap());
}

#[test]
fn a_relay_url_is_normalized_but_a_path_keeps_its_slash() {
    assert_eq!(
        RelayUrl::parse("WSS://Relay.Example").unwrap().as_str(),
        "wss://relay.example"
    );
    assert_eq!(
        RelayUrl::parse("wss://relay.example:443").unwrap().as_str(),
        "wss://relay.example"
    );
    assert_eq!(
        RelayUrl::parse("wss://relay.example:444").unwrap().as_str(),
        "wss://relay.example:444"
    );
    assert_eq!(
        RelayUrl::parse("wss://relay.example/path/")
            .unwrap()
            .as_str(),
        "wss://relay.example/path/"
    );
    assert_eq!(
        RelayUrl::parse("wss://relay.example/path")
            .unwrap()
            .as_str(),
        "wss://relay.example/path"
    );
}

#[test]
fn a_relay_url_serializes_in_its_spelling_and_parses_back() {
    let slash = RelayUrl::parse("wss://a.example/").unwrap();
    let json = serde_json::to_string(&slash).unwrap();

    assert_eq!(json, "\"wss://a.example/\"");
    assert_eq!(
        serde_json::from_str::<RelayUrl>(&json).unwrap().as_str(),
        "wss://a.example/"
    );
    assert!(serde_json::from_str::<RelayUrl>("\"https://a.example\"").is_err());
}

// Filters.

#[test]
fn a_filter_writes_nip01_json() {
    assert_eq!(serde_json::to_string(&Filter::new()).unwrap(), "{}");

    let id = EventId::from_hex(&"ab".repeat(32)).unwrap();
    let filter = Filter::new()
        .id(id)
        .author(author())
        .kinds([Kind::TEXT_NOTE, Kind::METADATA])
        .since(Timestamp::from_secs(5))
        .until(Timestamp::from_secs(9))
        .limit(3)
        .hashtag("rust")
        .event(id)
        .pubkey(author());

    assert_eq!(
        serde_json::to_string(&filter).unwrap(),
        format!(
            "{{\"ids\":[\"{id}\"],\"authors\":[\"{AUTHOR_HEX}\"],\"kinds\":[0,1],\"since\":5,\
             \"until\":9,\"limit\":3,\"#e\":[\"{id}\"],\"#p\":[\"{AUTHOR_HEX}\"],\"#t\":[\"rust\"]}}"
        )
    );
}

#[test]
fn filter_helpers_name_their_tag_letters_and_values() {
    let coordinate = Coordinate::new(Kind::from(30_023), author()).identifier("slug");
    let filter = Filter::new().identifier("slug").coordinate(&coordinate);

    assert_eq!(
        filter.generic_tags[&SingleLetterTag::LOWERCASE_D],
        ["slug".to_owned()].into()
    );
    assert_eq!(
        filter.generic_tags[&SingleLetterTag::LOWERCASE_A],
        [coordinate.to_string()].into()
    );
    assert!(Filter::new().is_empty());
    assert!(!Filter::new().limit(0).is_empty());
}

#[test]
fn prepared_matching_reuses_tag_values_and_preserves_filter_bounds() {
    let event = event(
        Kind::TEXT_NOTE,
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

#[test]
fn matching_treats_absent_and_empty_collections_as_unconstrained() {
    let event = event(Kind::TEXT_NOTE, 10, [Tag::hashtag("rust")]);
    let mut open = Filter::new();
    open.ids = Some(Default::default());
    open.authors = Some(Default::default());
    open.kinds = Some(Default::default());

    assert!(matches_filter(&event, &Filter::new()));
    assert!(matches_filter(&event, &open));
    assert!(!matches_filter(&event, &Filter::new().kind(Kind::METADATA)));
    assert!(!matches_filter(
        &event,
        &Filter::new().id(EventId::from_byte_array([1; 32]))
    ));
    assert!(matches_filter(&event, &Filter::new().id(event.id)));
    assert!(!matches_filter(
        &event,
        &Filter::new().custom_tags(SingleLetterTag::LOWERCASE_T, Vec::<String>::new())
    ));
}

#[test]
fn tag_matching_uses_the_first_value_of_single_letter_tags_only() {
    let event = event(
        Kind::TEXT_NOTE,
        1,
        [
            tag(&["t", "first", "second"]),
            tag(&["tt", "long"]),
            tag(&["T", "upper"]),
        ],
    );

    assert!(matches_filter(&event, &Filter::new().hashtag("first")));
    assert!(!matches_filter(&event, &Filter::new().hashtag("second")));
    assert!(!matches_filter(
        &event,
        &Filter::new().custom_tag(SingleLetterTag::LOWERCASE_T, "long")
    ));
    assert!(matches_filter(
        &event,
        &Filter::new().custom_tag(SingleLetterTag::UPPERCASE_T, "upper")
    ));
    assert!(!matches_filter(&event, &Filter::new().hashtag("upper")));
}
