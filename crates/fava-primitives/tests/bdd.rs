use std::collections::HashSet;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, KIND_COMMENT, KIND_CONTACT_LIST,
    KIND_EVENT_DELETION, KIND_METADATA, KIND_RELAY_LIST, KIND_TEXT_NOTE, ParseError, PreparedEvent,
    PublicKey, RelayUrl, Signature, SingleLetterTag, Tag, Tags, Timestamp, VerifyError, authors,
    compute_id, coordinates, event_ids, hashtags, identifier, ids, is_addressable, is_ephemeral,
    is_replaceable, matches_filter, public_keys,
};
use sha2::{Digest, Sha256};

const CORPUS: &str = include_str!("corpus.jsonl");

#[derive(Debug, Default, World)]
struct W {
    event: Option<Event>,
    original_content: Option<String>,
    computed_id: Option<EventId>,
    hex_input: Option<String>,
    parsed_pubkey: Option<Result<PublicKey, ParseError>>,
    raw_tags: Vec<Tag>,
    built_tags: Vec<Tag>,
    filter: Option<FilterSnapshot>,
    parsed_relays: Vec<RelayUrl>,
    last_relay_parse: Option<Result<RelayUrl, ParseError>>,
}

fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

fn event_id(name: &str) -> EventId {
    let byte = match name {
        "event1" => 0xaa,
        "event2" => 0xbb,
        other => panic!("unknown event id name {other}"),
    };
    EventId::from_byte_array([byte; 32])
}

fn resolve(text: &str) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed {");
        resolved.push_str(&rest[..start]);
        let name = &rest[start + 1..end];
        let hex = match name {
            "alice" | "bob" | "carol" => key(name).to_hex(),
            "event1" | "event2" => event_id(name).to_hex(),
            other => panic!("unknown placeholder {{{other}}}"),
        };
        resolved.push_str(&hex);
        rest = &rest[end + 1..];
    }
    resolved.push_str(rest);
    resolved
}

fn parse_tag(cell: &str) -> Tag {
    let values: Vec<String> = serde_json::from_str(&resolve(cell)).expect("a tag is a JSON array");
    Tag::parse(values).expect("valid tag")
}

fn table_tags(step: &Step) -> Vec<Tag> {
    step.table
        .as_ref()
        .expect("step requires a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("a tag table has one JSON array per row");
            };
            parse_tag(cell)
        })
        .collect()
}

fn make_unsigned_event(
    kind: u16,
    author: &str,
    created_at: u64,
    content: &str,
    tags: Vec<Tag>,
) -> Event {
    let pubkey = key(author);
    let created_at = Timestamp::from_secs(created_at);
    let tags = Tags::from_list(tags);
    let id = compute_id(&pubkey, &created_at, kind, &tags, content);
    Event {
        id,
        pubkey,
        created_at,
        kind,
        tags,
        content: content.to_owned(),
        sig: None,
    }
}

fn current_event(w: &W) -> &Event {
    w.event.as_ref().expect("define an event first")
}

#[given(
    expr = "an unsigned event of kind {int} by {word} at creation time {int} with content {string} and tag {string}"
)]
fn unsigned_event_with_content_and_tag(
    w: &mut W,
    kind: u16,
    author: String,
    created_at: u64,
    content: String,
    tag_json: String,
) {
    let tag = parse_tag(&tag_json);
    w.event = Some(make_unsigned_event(
        kind,
        &author,
        created_at,
        &content,
        vec![tag],
    ));
}

#[given(expr = "an unsigned event of kind {int} by {word} with raw tags")]
fn unsigned_event_with_raw_tags(w: &mut W, kind: u16, author: String, step: &Step) {
    let tags = table_tags(step);
    w.raw_tags = tags.clone();
    w.event = Some(make_unsigned_event(kind, &author, 1_700_000_000, "", tags));
}

#[given(expr = "an unsigned event of kind {int} by {word} with no tags")]
fn unsigned_event_with_no_tags(w: &mut W, kind: u16, author: String) {
    w.event = Some(make_unsigned_event(
        kind,
        &author,
        1_700_000_000,
        "",
        vec![],
    ));
}

#[given("a signed event parsed from the real relay corpus")]
fn signed_event_from_corpus(w: &mut W) {
    let line = CORPUS
        .lines()
        .find(|line| !line.trim().is_empty())
        .expect("corpus has events");
    let event: Event = serde_json::from_str(line).expect("corpus event parses");
    w.original_content = Some(event.content.clone());
    w.event = Some(event);
}

#[given("a 64-character hex public key in uppercase")]
fn uppercase_hex_pubkey(w: &mut W) {
    w.hex_input = Some(key("alice").to_hex().to_uppercase());
}

#[given("the baseline kind constants")]
fn baseline_kind_constants(_w: &mut W) {}

#[when("its canonical NIP-01 id is computed")]
fn compute_canonical_id(w: &mut W) {
    let event = current_event(w);
    w.computed_id = Some(event.compute_id());
}

#[when(expr = "the event content is tampered to {string}")]
fn tamper_event_content(w: &mut W, content: String) {
    w.event.as_mut().expect("event").content = content;
}

#[when("the event content is restored and its signature is corrupted")]
fn restore_content_and_corrupt_sig(w: &mut W) {
    let event = w.event.as_mut().expect("event");
    event.content = w.original_content.clone().expect("original content");
    let mut bytes = event.sig.expect("signed event").to_bytes();
    bytes[0] ^= 0xff;
    event.sig = Some(Signature::from_byte_array(bytes));
}

#[when("it is parsed as a public key")]
fn parse_stored_hex_pubkey(w: &mut W) {
    let input = w.hex_input.as_ref().expect("hex input");
    w.parsed_pubkey = Some(input.parse::<PublicKey>());
}

#[when(expr = "the string {string} is parsed as a public key")]
fn parse_string_as_pubkey(w: &mut W, text: String) {
    w.parsed_pubkey = Some(text.parse::<PublicKey>());
}

#[when(
    expr = "standard tags are constructed for {word}, {word}, identifier {string}, hashtag {string}, expiration {int}, and coordinate {string} with relay {string}"
)]
fn construct_standard_tags(
    w: &mut W,
    ev_name: String,
    pk_name: String,
    ident: String,
    hashtag: String,
    expiration: u64,
    coord_str: String,
    relay_str: String,
) {
    let coord: Coordinate = resolve(&coord_str).parse().expect("valid coordinate");
    let relay = RelayUrl::parse(&relay_str).expect("valid relay");
    w.built_tags = vec![
        Tag::event(event_id(&ev_name)),
        Tag::public_key(key(&pk_name)),
        Tag::identifier(ident),
        Tag::hashtag(hashtag),
        Tag::expiration(Timestamp::from_secs(expiration)),
        Tag::coordinate(&coord, Some(&relay)),
    ];
}

#[when(
    expr = "matched against a filter with kinds {string}, author {word}, hashtag {string}, since {int}, until {int}, and limit {int}"
)]
fn build_full_filter(
    w: &mut W,
    kinds_csv: String,
    author: String,
    hashtag: String,
    since: u64,
    until: u64,
    limit: usize,
) {
    let kinds: Vec<u16> = kinds_csv
        .split(',')
        .map(|s| s.trim().parse::<u16>().expect("u16 kind"))
        .collect();
    w.filter = Some(
        FilterSnapshot::new()
            .kinds(kinds)
            .author(key(&author))
            .hashtag(hashtag)
            .since(Timestamp::from_secs(since))
            .until(Timestamp::from_secs(until))
            .limit(limit),
    );
}

#[when(expr = "matched against a filter with kind {int}")]
fn build_kind_filter(w: &mut W, kind: u16) {
    w.filter = Some(FilterSnapshot::new().kind(kind));
}

#[when(expr = "matched against a filter with author {word}")]
fn build_author_filter(w: &mut W, author: String) {
    w.filter = Some(FilterSnapshot::new().author(key(&author)));
}

#[when(expr = "matched against a filter with since {int}")]
fn build_since_filter(w: &mut W, since: u64) {
    w.filter = Some(FilterSnapshot::new().since(Timestamp::from_secs(since)));
}

#[when(expr = "matched against a filter with kind {int} and an empty authors list")]
fn build_empty_authors_filter(w: &mut W, kind: u16) {
    w.filter = Some(FilterSnapshot::new().kind(kind).authors(Vec::new()));
}

#[when("the relay URLs are parsed")]
fn parse_relay_urls_table(w: &mut W, step: &Step) {
    w.parsed_relays = step
        .table
        .as_ref()
        .expect("table")
        .rows
        .iter()
        .map(|row| RelayUrl::parse(&row[0]).expect("valid relay url"))
        .collect();
}

#[when(expr = "{string} is parsed as a relay URL")]
fn parse_single_relay_url(w: &mut W, text: String) {
    w.last_relay_parse = Some(RelayUrl::parse(&text));
}

#[then("the computed id matches the SHA-256 of its NIP-01 serialization")]
fn check_nip01_sha256(w: &mut W) {
    let event = current_event(w);
    let computed = w.computed_id.expect("compute id first");
    let canonical = serde_json::to_vec(&(
        0u8,
        &event.pubkey,
        &event.created_at,
        event.kind,
        &event.tags,
        &event.content,
    ))
    .unwrap();
    let expected = EventId::from_byte_array(Sha256::digest(canonical).into());
    assert_eq!(computed, expected);
    assert_eq!(computed, event.id);
}

#[then("the event has no signature")]
fn check_no_signature(w: &mut W) {
    assert!(current_event(w).sig.is_none());
}

#[then("verifying the event succeeds")]
fn check_verify_ok(w: &mut W) {
    assert_eq!(current_event(w).verify(), Ok(()));
}

#[then("verifying the event fails as unsigned")]
fn check_verify_unsigned(w: &mut W) {
    assert_eq!(current_event(w).verify(), Err(VerifyError::Unsigned));
}

#[then("verifying the event fails with an id mismatch")]
fn check_verify_id_mismatch(w: &mut W) {
    assert_eq!(current_event(w).verify(), Err(VerifyError::Id));
}

#[then("verifying the event fails with an invalid signature")]
fn check_verify_invalid_sig(w: &mut W) {
    assert_eq!(current_event(w).verify(), Err(VerifyError::Signature));
}

#[then("public key parsing succeeds and renders as lowercase hex")]
fn check_pubkey_ok_lowercase(w: &mut W) {
    let pk = w
        .parsed_pubkey
        .as_ref()
        .expect("parse pubkey first")
        .as_ref()
        .expect("expected Ok");
    let expected = w.hex_input.as_ref().expect("hex input").to_lowercase();
    assert_eq!(pk.to_hex(), expected);
    assert_eq!(pk.to_string(), expected);
}

#[then("public key parsing fails")]
fn check_pubkey_err(w: &mut W) {
    assert!(
        w.parsed_pubkey
            .as_ref()
            .expect("parse pubkey first")
            .is_err()
    );
}

#[then("the baseline kind constant values are")]
fn check_kind_constants(_w: &mut W, step: &Step) {
    for row in step.table.as_ref().expect("table").rows.iter().skip(1) {
        let expected: u16 = row[1].parse().expect("u16");
        let actual: u16 = match row[0].as_str() {
            "KIND_METADATA" => KIND_METADATA,
            "KIND_TEXT_NOTE" => KIND_TEXT_NOTE,
            "KIND_CONTACT_LIST" => KIND_CONTACT_LIST,
            "KIND_EVENT_DELETION" => KIND_EVENT_DELETION,
            "KIND_COMMENT" => KIND_COMMENT,
            "KIND_RELAY_LIST" => KIND_RELAY_LIST,
            other => panic!("unknown constant {other}"),
        };
        assert_eq!(actual, expected, "constant {}", row[0]);
    }
}

#[then("kind classification reports")]
fn check_kind_classification(_w: &mut W, step: &Step) {
    for row in step.table.as_ref().expect("table").rows.iter().skip(1) {
        let kind: u16 = row[0].parse().expect("u16");
        let class = row[1].as_str();
        assert_eq!(is_replaceable(kind), class == "replaceable", "kind {kind}");
        assert_eq!(is_ephemeral(kind), class == "ephemeral", "kind {kind}");
        assert_eq!(is_addressable(kind), class == "addressable", "kind {kind}");
    }
}

#[then(expr = "its coordinate is {string}")]
fn check_event_coordinate(w: &mut W, expected: String) {
    let coord = current_event(w)
        .coordinate()
        .expect("expected a coordinate");
    assert_eq!(coord.to_string(), resolve(&expected));
}

#[then(
    expr = "parsing {string} as a coordinate yields kind {int}, author {word}, and identifier {string}"
)]
fn check_parse_coordinate(_w: &mut W, text: String, kind: u16, author: String, ident: String) {
    let coord: Coordinate = resolve(&text).parse().expect("valid coordinate");
    assert_eq!(coord.kind, kind);
    assert_eq!(coord.public_key, key(&author));
    assert_eq!(coord.identifier, ident);
}

#[then("it has no coordinate")]
fn check_no_coordinate(w: &mut W) {
    assert_eq!(current_event(w).coordinate(), None);
}

#[then(expr = "the event preserves all {int} tags in order")]
fn check_preserves_tags(w: &mut W, count: usize) {
    let event = current_event(w);
    assert_eq!(event.tags.len(), count);
    assert_eq!(event.tags.as_slice(), w.raw_tags.as_slice());
}

#[then(expr = "extracting public_keys yields {word} and {word}")]
fn check_extract_public_keys(w: &mut W, first: String, second: String) {
    assert_eq!(public_keys(current_event(w)), vec![key(&first), key(&second)]);
}

#[then(expr = "extracting event_ids yields {word}")]
fn check_extract_event_ids(w: &mut W, ev_name: String) {
    assert_eq!(event_ids(current_event(w)), vec![event_id(&ev_name)]);
}

#[then(expr = "extracting coordinates yields {string}")]
fn check_extract_coordinates(w: &mut W, expected: String) {
    let actual: Vec<String> = coordinates(current_event(w))
        .into_iter()
        .map(|c| c.to_string())
        .collect();
    assert_eq!(actual, vec![resolve(&expected)]);
}

#[then(expr = "extracting hashtags yields {string}")]
fn check_extract_hashtags(w: &mut W, expected: String) {
    assert_eq!(hashtags(current_event(w)), vec![expected]);
}

#[then(expr = "extracting identifier yields {string}")]
fn check_extract_identifier(w: &mut W, expected: String) {
    assert_eq!(identifier(current_event(w)), Some(expected));
}

#[then("extracting ids yields the event's own id")]
fn check_extract_ids(w: &mut W) {
    let event = current_event(w);
    assert_eq!(ids(event), [event.id]);
}

#[then(expr = "extracting authors yields {word}")]
fn check_extract_authors(w: &mut W, author: String) {
    assert_eq!(authors(current_event(w)), [key(&author)]);
}

#[then("the constructed tags are")]
fn check_constructed_tags(w: &mut W, step: &Step) {
    assert_eq!(w.built_tags, table_tags(step));
}

#[then(expr = "filtering on single-letter tag {string} with value {string} matches")]
fn check_single_letter_matches(w: &mut W, letter: String, value: String) {
    let tag: SingleLetterTag = letter.parse().expect("valid single-letter tag");
    let filter = FilterSnapshot::new().custom_tag(tag, value);
    let event = current_event(w);
    assert!(matches_filter(event, &filter));
    assert!(PreparedEvent::new(event).matches(&filter));
}

#[then(expr = "filtering on single-letter tag {string} with value {string} does not match")]
fn check_single_letter_not_matches(w: &mut W, letter: String, value: String) {
    let tag: SingleLetterTag = letter.parse().expect("valid single-letter tag");
    let filter = FilterSnapshot::new().custom_tag(tag, value);
    let event = current_event(w);
    assert!(!matches_filter(event, &filter));
    assert!(!PreparedEvent::new(event).matches(&filter));
}

#[then("the filter matches directly and via PreparedEvent")]
fn check_filter_matches(w: &mut W) {
    let event = current_event(w);
    let filter = w.filter.as_ref().expect("filter");
    assert!(matches_filter(event, filter));
    assert!(PreparedEvent::new(event).matches(filter));
}

#[then("the filter does not match directly or via PreparedEvent")]
fn check_filter_not_matches(w: &mut W) {
    let event = current_event(w);
    let filter = w.filter.as_ref().expect("filter");
    assert!(!matches_filter(event, filter));
    assert!(!PreparedEvent::new(event).matches(filter));
}

#[then(
    expr = "serializing the filter produces NIP-01 JSON with hex author {word}, kinds {string}, and hashtag {string}"
)]
fn check_filter_json(w: &mut W, author: String, kinds_csv: String, hashtag: String) {
    let filter = w.filter.as_ref().expect("filter");
    let value = serde_json::to_value(filter).expect("filter serializes");
    let expected_kinds: Vec<u64> = kinds_csv
        .split(',')
        .map(|s| s.trim().parse::<u64>().unwrap())
        .collect();
    assert_eq!(value["authors"], serde_json::json!([key(&author).to_hex()]));
    assert_eq!(value["kinds"], serde_json::json!(expected_kinds));
    assert_eq!(value["#t"], serde_json::json!([hashtag]));
}

#[then("the filter reports matches_nothing")]
fn check_matches_nothing(w: &mut W) {
    assert!(w.filter.as_ref().expect("filter").matches_nothing());
}

#[then(expr = "all parsed relay URLs compare equal and deduplicate to {int} unique relay")]
fn check_relay_dedup(w: &mut W, expected_count: usize) {
    assert!(!w.parsed_relays.is_empty());
    let first = &w.parsed_relays[0];
    for relay in &w.parsed_relays[1..] {
        assert_eq!(first, relay);
    }
    let unique: HashSet<&RelayUrl> = w.parsed_relays.iter().collect();
    assert_eq!(unique.len(), expected_count);
}

#[then("relay URL parsing fails")]
fn check_relay_parse_fails(w: &mut W) {
    assert!(
        w.last_relay_parse
            .as_ref()
            .expect("parse relay url first")
            .is_err()
    );
}

#[then("relay URL parsing succeeds")]
fn check_relay_parse_succeeds(w: &mut W) {
    assert!(
        w.last_relay_parse
            .as_ref()
            .expect("parse relay url first")
            .is_ok()
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
