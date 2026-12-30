use std::collections::HashSet;

use super::*;

const AUTHOR_HEX: &str = "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798";

fn author() -> PublicKey {
    PublicKey::from_hex(AUTHOR_HEX).unwrap()
}

fn event(kind: u16, created_at: u64, tags: impl IntoIterator<Item = Tag>) -> Event {
    let pubkey = author();
    let created_at = Timestamp::from_secs(created_at);
    let tags = tags.into_iter().collect();
    Event {
        id: compute_id(&pubkey, &created_at, kind, &tags, ""),
        pubkey,
        created_at,
        kind,
        tags,
        content: String::new(),
        sig: None,
    }
}

fn tag(values: &[&str]) -> Tag {
    Tag::parse(values.iter().copied()).unwrap()
}

// Events, ids and the corpus.

#[test]
fn verify_names_a_missing_signature_and_a_changed_event() {
    let mut event = event(KIND_TEXT_NOTE, 1, []);
    assert_eq!(event.verify(), Err(VerifyError::Unsigned));

    event.content = "changed".into();
    assert_eq!(event.verify(), Err(VerifyError::Id));
}

#[test]
fn the_id_hashes_the_nip01_serialization_with_json_escapes() {
    let mut event = event(KIND_TEXT_NOTE, 1_700_000_000, [tag(&["t", "x"])]);
    event.content = "a\"b\\c\nd é😀".into();
    event.id = event.compute_id();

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
    assert!(
        "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg"
            .parse::<PublicKey>()
            .is_err()
    );
    assert_eq!(AUTHOR_HEX.parse::<PublicKey>().unwrap(), author());
}

#[test]
fn p_tags_with_an_npub_value_name_no_public_key() {
    let hex = tag(&["p", AUTHOR_HEX]);
    let npub = tag(&[
        "p",
        "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg",
    ]);
    let note = event(KIND_TEXT_NOTE, 1, [npub, hex, tag(&["p"])]);

    assert_eq!(public_keys(&note), vec![author()]);
}

// Kinds.

#[test]
fn replaceable_ephemeral_and_addressable_ranges() {
    for replaceable in [0, 3, 10_000, 10_002, 19_999] {
        assert!(is_replaceable(replaceable), "{replaceable}");
    }
    for ordinary in [1, 2, 4, 5, 7, 9_999, 20_000, 30_000] {
        assert!(!is_replaceable(ordinary), "{ordinary}");
    }
    assert!(is_ephemeral(20_000));
    assert!(is_ephemeral(29_999));
    assert!(!is_ephemeral(30_000));
    assert!(is_addressable(30_000));
    assert!(is_addressable(39_999));
    assert!(!is_addressable(40_000));
}

// Deviation: kind 41 is not replaceable (assumption A8).
#[test]
fn kind_41_is_not_replaceable() {
    let kind = 41;

    assert!(!is_replaceable(kind));
    assert!(!is_addressable(kind));
    assert_eq!(event(kind, 1, []).coordinate(), None);
}

#[test]
fn kind_constants_are_the_well_known_numbers() {
    assert_eq!(KIND_METADATA, 0);
    assert_eq!(KIND_TEXT_NOTE, 1);
    assert_eq!(KIND_CONTACT_LIST, 3);
    assert_eq!(KIND_EVENT_DELETION, 5);
    assert_eq!(KIND_COMMENT, 1111);
    assert_eq!(KIND_RELAY_LIST, 10_002);
}

#[test]
fn kinds_serialize_as_plain_numbers() {
    assert_eq!(serde_json::to_string(&u16::MAX).unwrap(), "65535");
    assert_eq!(serde_json::from_str::<u16>("3").unwrap(), KIND_CONTACT_LIST);
    assert!(serde_json::from_str::<u16>("65536").is_err());
    assert!(serde_json::from_str::<u16>("-1").is_err());
}

#[test]
fn a_coordinate_kind_must_be_a_number_from_0_to_65535() {
    let parse = |kind: &str| format!("{kind}:{AUTHOR_HEX}:").parse::<Coordinate>();

    assert_eq!(parse("5").unwrap().kind, KIND_EVENT_DELETION);
    assert_eq!(parse("65535").unwrap().kind, u16::MAX);
    assert!(parse("65536").is_err());
    assert!(parse("x").is_err());
}

#[test]
fn ordinary_replaceable_coordinates_ignore_an_incidental_d_tag() {
    let old = event(KIND_METADATA, 1, [Tag::identifier("old")]);
    let new = event(KIND_METADATA, 2, [Tag::identifier("new")]);

    assert_eq!(old.coordinate(), new.coordinate());
}

#[test]
fn an_addressable_event_is_addressed_by_its_first_d_tag() {
    let addressable = event(30_023, 1, [tag(&["d", "first"]), tag(&["d", "second"])]);
    let without = event(30_023, 1, []);

    assert_eq!(addressable.coordinate().unwrap().identifier, "first");
    assert_eq!(without.coordinate().unwrap().identifier, "");
    assert_eq!(event(KIND_TEXT_NOTE, 1, []).coordinate(), None);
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
    let coordinate = Coordinate::new(30_023, author()).identifier("slug");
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
    let note = event(1, 1, tags.iter().cloned());

    assert_eq!(identifier(&note).as_deref(), Some("first"));
    assert_eq!(tags.expiration(), Some(Timestamp::from_secs(20)));
}

#[test]
fn a_d_tag_without_a_value_or_a_bad_expiration_reads_as_absent() {
    assert_eq!(
        identifier(&event(1, 1, [tag(&["d"]), tag(&["d", "later"])])),
        None
    );
    assert_eq!(
        identifier(&event(1, 1, [tag(&["d", ""])])).as_deref(),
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
    assert_eq!(identifier(&event(1, 1, [])), None);
}

#[test]
fn tags_extract_only_well_formed_references() {
    let id = EventId::from_hex(&"cd".repeat(32)).unwrap();
    let note = event(
        KIND_TEXT_NOTE,
        1,
        [
            tag(&["e", &id.to_hex(), "wss://hint.example"]),
            tag(&["e", "not hex"]),
            tag(&["p", AUTHOR_HEX, "wss://hint.example"]),
            tag(&["P", AUTHOR_HEX]),
            tag(&["t", "one"]),
            tag(&["t", "two"]),
            tag(&["d", "first"]),
            tag(&["d", "second"]),
        ],
    );

    assert_eq!(event_ids(&note), vec![id]);
    assert_eq!(public_keys(&note), vec![author()]);
    assert_eq!(hashtags(&note), vec!["one", "two"]);
    assert_eq!(identifier(&note), Some("first".to_owned()));
    assert_eq!(ids(&note), [note.id]);
    assert_eq!(authors(&note), [author()]);
    assert_eq!(coordinates(&note), Vec::<Coordinate>::new());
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

    assert_eq!(coordinate.kind, 30_023);
    assert_eq!(coordinate.public_key, author());
    assert_eq!(coordinate.identifier, "a:b:c");
    assert_eq!(coordinate.to_string(), text);
}

#[test]
fn a_coordinate_may_have_an_empty_identifier_and_needs_all_three_parts() {
    let empty: Coordinate = format!("0:{AUTHOR_HEX}:").parse().unwrap();

    assert_eq!(empty, Coordinate::new(KIND_METADATA, author()));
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
        "1:npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg:d"
            .parse::<Coordinate>()
            .is_err()
    );
}

#[test]
fn a_tags_with_colon_identifiers_are_read_whole() {
    let note = event(
        1,
        1,
        [
            tag(&["a", &format!("30023:{AUTHOR_HEX}:one:two")]),
            tag(&["a", "garbage"]),
        ],
    );

    let coordinates = coordinates(&note);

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
    assert_eq!(serde_json::to_string(&FilterSnapshot::new()).unwrap(), "{}");

    let id = EventId::from_hex(&"ab".repeat(32)).unwrap();
    let filter = FilterSnapshot::new()
        .id(id)
        .author(author())
        .kinds([KIND_TEXT_NOTE, KIND_METADATA])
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
    let coordinate = Coordinate::new(30_023, author()).identifier("slug");
    let filter = FilterSnapshot::new()
        .identifier("slug")
        .coordinate(&coordinate);

    assert_eq!(
        filter.generic_tags[&SingleLetterTag::LOWERCASE_D],
        ["slug".to_owned()].into()
    );
    assert_eq!(
        filter.generic_tags[&SingleLetterTag::LOWERCASE_A],
        [coordinate.to_string()].into()
    );
    assert!(FilterSnapshot::new().is_empty());
    assert!(!FilterSnapshot::new().limit(0).is_empty());
}

#[test]
fn prepared_matching_reuses_tag_values_and_preserves_filter_bounds() {
    let event = event(
        KIND_TEXT_NOTE,
        10,
        [
            Tag::hashtag("rust"),
            Tag::hashtag("nostr"),
            Tag::hashtag("rust"),
        ],
    );
    let prepared = PreparedEvent::new(&event);
    assert!(
        prepared.matches(
            &FilterSnapshot::new()
                .author(author())
                .hashtags(["other", "rust"])
        )
    );
    assert!(
        prepared.matches(
            &FilterSnapshot::new()
                .since(Timestamp::from_secs(10))
                .until(Timestamp::from_secs(10))
                .limit(0)
        )
    );
    assert!(!prepared.matches(&FilterSnapshot::new().since(Timestamp::from_secs(11))));
    assert!(!prepared.matches(&FilterSnapshot::new().hashtag("missing")));
    assert_eq!(
        prepared
            .tag_values()
            .map(|(_, value)| value)
            .collect::<Vec<_>>(),
        vec!["nostr", "rust"]
    );
}

#[test]
fn prepared_for_mask_matches_parity_and_skips_unmasked_tags() {
    let other_pk = PublicKey::from_byte_array([9; 32]);
    let upper_h = SingleLetterTag::from_char('H').unwrap();
    let event = event(
        KIND_TEXT_NOTE,
        42,
        [
            Tag::hashtag("rust"),
            Tag::public_key(other_pk),
            Tag::identifier("slug"),
            Tag::custom("H", ["upper"]),
            Tag::custom("client", ["ignored-multi-char"]),
        ],
    );

    let full = PreparedEvent::new(&event);
    let mask = FilterTagMask::new()
        .with(SingleLetterTag::LOWERCASE_T)
        .with(upper_h);
    let masked = PreparedEvent::new_for_mask(&event, mask);

    // Exact parity on masked letters and field-only filters.
    let matching_filters = [
        FilterSnapshot::new().kind(KIND_TEXT_NOTE),
        FilterSnapshot::new().hashtag("rust"),
        FilterSnapshot::new().custom_tag(upper_h, "upper"),
        FilterSnapshot::new()
            .hashtag("rust")
            .custom_tag(upper_h, "upper"),
        FilterSnapshot::new().hashtag("missing"),
    ];
    for filter in &matching_filters {
        assert_eq!(masked.matches(filter), full.matches(filter));
    }

    // Unmasked tag letters (#p, #d) were skipped and are not indexed.
    let indexed_letters: std::collections::BTreeSet<_> =
        masked.tag_values().map(|(letter, _)| letter).collect();
    assert_eq!(
        indexed_letters,
        std::collections::BTreeSet::from([SingleLetterTag::LOWERCASE_T, upper_h])
    );
    assert!(full.matches(&FilterSnapshot::new().pubkey(other_pk)));
    assert!(!masked.matches(&FilterSnapshot::new().pubkey(other_pk)));
    assert!(full.matches(&FilterSnapshot::new().identifier("slug")));
    assert!(!masked.matches(&FilterSnapshot::new().identifier("slug")));
}

#[test]
fn prepared_for_mask_empty_visits_zero_tags_and_slices_bound_to_64() {
    let tags: Vec<Tag> = (0..150)
        .map(|i| {
            if i == 140 {
                Tag::hashtag("needle")
            } else {
                Tag::custom("x", [format!("v{i}")])
            }
        })
        .collect();
    let event = event(KIND_TEXT_NOTE, 10, tags);

    // Empty mask visits zero tags.
    let empty = PreparedEvent::new_for_mask(&event, FilterTagMask::EMPTY);
    assert!(empty.is_complete());
    assert_eq!(empty.visited_tags(), 0);
    assert!(empty.matches(&FilterSnapshot::new().kind(KIND_TEXT_NOTE)));

    // Resumable extraction bounds each slice to <= 64 tag visits even if caller requests more.
    let mask = FilterTagMask::new().with(SingleLetterTag::LOWERCASE_T);
    let mut sliced = PreparedEvent::start_for_mask(&event, mask);
    assert!(!sliced.is_complete());
    assert_eq!(sliced.visited_tags(), 0);

    let first = sliced.advance_tag_slice(200);
    assert_eq!(first, PreparedEvent::MAX_TAG_VISITS_PER_SLICE);
    assert_eq!(first, 64);
    assert!(!sliced.is_complete());

    let second = sliced.advance_tag_slice(200);
    assert_eq!(second, 64);
    assert!(!sliced.is_complete());

    let third = sliced.advance_tag_slice(200);
    assert_eq!(third, 22);
    assert!(sliced.is_complete());
    assert_eq!(sliced.visited_tags(), 150);
    assert_eq!(sliced.advance_tag_slice(64), 0);

    let target = FilterSnapshot::new().hashtag("needle");
    assert!(sliced.matches(&target));
    assert_eq!(
        sliced.matches(&target),
        PreparedEvent::new(&event).matches(&target)
    );
    // Unmasked 'x' tags were never stored.
    assert_eq!(
        sliced.tag_values().collect::<Vec<_>>(),
        vec![(SingleLetterTag::LOWERCASE_T, "needle")]
    );
}

#[test]
fn an_absent_collection_is_unconstrained_and_an_empty_one_matches_nothing() {
    let event = event(KIND_TEXT_NOTE, 10, [Tag::hashtag("rust")]);
    assert!(matches_filter(&event, &FilterSnapshot::new()));
    assert!(!FilterSnapshot::new().matches_nothing());
    for empty in 0..3 {
        let mut filter = FilterSnapshot::new();
        match empty {
            0 => filter.ids = Some(Default::default()),
            1 => filter.authors = Some(Default::default()),
            _ => filter.kinds = Some(Default::default()),
        }
        assert!(filter.matches_nothing());
        assert!(!matches_filter(&event, &filter));
    }
    assert!(
        FilterSnapshot::new()
            .custom_tags(SingleLetterTag::LOWERCASE_T, Vec::<String>::new())
            .matches_nothing()
    );
    assert!(!matches_filter(
        &event,
        &FilterSnapshot::new().kind(KIND_METADATA)
    ));
    assert!(!matches_filter(
        &event,
        &FilterSnapshot::new().id(EventId::from_byte_array([1; 32]))
    ));
    assert!(matches_filter(&event, &FilterSnapshot::new().id(event.id)));
    assert!(!matches_filter(
        &event,
        &FilterSnapshot::new().custom_tags(SingleLetterTag::LOWERCASE_T, Vec::<String>::new())
    ));
}

#[test]
fn tag_matching_uses_the_first_value_of_single_letter_tags_only() {
    let event = event(
        KIND_TEXT_NOTE,
        1,
        [
            tag(&["t", "first", "second"]),
            tag(&["tt", "long"]),
            tag(&["T", "upper"]),
        ],
    );

    assert!(matches_filter(
        &event,
        &FilterSnapshot::new().hashtag("first")
    ));
    assert!(!matches_filter(
        &event,
        &FilterSnapshot::new().hashtag("second")
    ));
    assert!(!matches_filter(
        &event,
        &FilterSnapshot::new().custom_tag(SingleLetterTag::LOWERCASE_T, "long")
    ));
    assert!(matches_filter(
        &event,
        &FilterSnapshot::new().custom_tag(SingleLetterTag::UPPERCASE_T, "upper")
    ));
    assert!(!matches_filter(
        &event,
        &FilterSnapshot::new().hashtag("upper")
    ));
}

#[test]
fn a_filter_deserializes_valid_fields_empty_arrays_limit_zero_and_ignores_unknown_keys() {
    use std::collections::BTreeSet;

    assert_eq!(
        serde_json::from_str::<FilterSnapshot>("{}").unwrap(),
        FilterSnapshot::new()
    );

    let id = EventId::from_hex(&"ab".repeat(32)).unwrap();
    let expected = FilterSnapshot::new()
        .id(id)
        .author(author())
        .kinds([KIND_METADATA, KIND_TEXT_NOTE])
        .since(Timestamp::from_secs(5))
        .until(Timestamp::from_secs(9))
        .limit(3)
        .hashtag("rust")
        .custom_tag(SingleLetterTag::UPPERCASE_T, "RUST")
        .event(id)
        .pubkey(author());

    let encoded = serde_json::to_string(&expected).unwrap();
    let decoded: FilterSnapshot = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, expected);

    // Unknown non-# keys (such as NIP-50 "search") are ignored rather than rejected.
    let with_unknown: FilterSnapshot = serde_json::from_str(
        r#"{"kinds":[1],"limit":0,"search":"nostr","extra":{"nested":[1,true,null]}}"#,
    )
    .unwrap();
    assert_eq!(with_unknown, FilterSnapshot::new().kind(1).limit(0));
    assert_eq!(with_unknown.limit, Some(0));

    // Empty arrays are preserved as Some(empty) and match nothing.
    let empty_arrays: FilterSnapshot =
        serde_json::from_str(r##"{"ids":[],"authors":[],"kinds":[],"#t":[]}"##).unwrap();
    assert_eq!(empty_arrays.ids, Some(BTreeSet::new()));
    assert_eq!(empty_arrays.authors, Some(BTreeSet::new()));
    assert_eq!(empty_arrays.kinds, Some(BTreeSet::new()));
    assert_eq!(
        empty_arrays.generic_tags.get(&SingleLetterTag::LOWERCASE_T),
        Some(&BTreeSet::new())
    );
    assert!(empty_arrays.matches_nothing());

    // Escaped '#' tag key decodes properly.
    let escaped: FilterSnapshot = serde_json::from_str(r#"{"\u0023t":["rust"]}"#).unwrap();
    assert_eq!(escaped, FilterSnapshot::new().hashtag("rust"));
}

#[test]
fn a_filter_rejects_malformed_tags_duplicates_nulls_negatives_and_bad_hex() {
    let valid_id = "ab".repeat(32);
    let invalid_cases = [
        // Non-object top-level values.
        "[]",
        "null",
        "\"filter\"",
        // Malformed '#' tag keys.
        r##"{"#":["x"]}"##,
        r##"{"#ab":["x"]}"##,
        r##"{"#1":["x"]}"##,
        r##"{"#-":["x"]}"##,
        r##"{"#é":["x"]}"##,
        r##"{"# t":["x"]}"##,
        r##"{"#t":[123]}"##,
        r##"{"#t":"rust"}"##,
        // Duplicate keys.
        &format!(r#"{{"ids":["{valid_id}"],"ids":["{valid_id}"]}}"#),
        &format!(r#"{{"authors":["{AUTHOR_HEX}"],"authors":["{AUTHOR_HEX}"]}}"#),
        r#"{"kinds":[1],"kinds":[2]}"#,
        r#"{"since":1,"since":2}"#,
        r#"{"until":1,"until":2}"#,
        r#"{"limit":1,"limit":2}"#,
        r##"{"#t":["a"],"#t":["b"]}"##,
        r##"{"#T":["a"],"#T":["b"]}"##,
        // Null optional fields.
        r#"{"ids":null}"#,
        r#"{"authors":null}"#,
        r#"{"kinds":null}"#,
        r#"{"since":null}"#,
        r#"{"until":null}"#,
        r#"{"limit":null}"#,
        r##"{"#t":null}"##,
        // Negative integers and out-of-range kinds.
        r#"{"kinds":[-1]}"#,
        r#"{"kinds":[65536]}"#,
        r#"{"since":-1}"#,
        r#"{"until":-1}"#,
        r#"{"limit":-1}"#,
        // Invalid hex ids and authors.
        r#"{"ids":["abcd"]}"#,
        r#"{"ids":["zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"]}"#,
        r#"{"authors":["abcd"]}"#,
        r#"{"authors":["npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg"]}"#,
    ];

    for raw in invalid_cases {
        assert!(
            serde_json::from_str::<FilterSnapshot>(raw).is_err(),
            "expected filter rejection for {raw}"
        );
    }
}
