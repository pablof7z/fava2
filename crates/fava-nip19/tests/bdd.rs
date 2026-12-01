use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_nip19::{Error, Nip19, decode, encode};
use fava_primitives::{Event, EventId, PublicKey, Tag, Tags, Timestamp};

#[derive(Debug, Default, World)]
struct W {
    public_key: Option<PublicKey>,
    private_key: Option<[u8; 32]>,
    event_id: Option<EventId>,
    event: Option<Event>,
    encoded: Option<Result<String, Error>>,
    decoded: Option<Result<Nip19, Error>>,
}

fn named_key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

fn parse_hex32(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64, "expected 64-character hex string");
    let (chunks, remainder) = hex.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty());
    let mut bytes = [0u8; 32];
    for (slot, chunk) in bytes.iter_mut().zip(chunks) {
        let pair = std::str::from_utf8(chunk).expect("hex is ASCII");
        *slot = u8::from_str_radix(pair, 16).expect("valid hex byte");
    }
    bytes
}

fn to_hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn table_relays(step: &Step) -> Vec<String> {
    step.table
        .as_ref()
        .expect("step requires a relay table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("each relay row has one cell");
            };
            cell.clone()
        })
        .collect()
}

fn build_event(kind: u16, author: &str, d_tag: Option<&str>) -> Event {
    let mut tags = Tags::new();
    if let Some(d) = d_tag {
        tags.push(Tag::parse(["d", d]).expect("valid d tag"));
    }
    Event {
        id: EventId::from_byte_array([42; 32]),
        pubkey: named_key(author),
        created_at: Timestamp::from_secs(1_000),
        kind,
        tags,
        content: String::new(),
        sig: None,
    }
}

fn encoded_text(w: &W) -> &str {
    w.encoded
        .as_ref()
        .expect("encode a value first")
        .as_ref()
        .expect("encoding should have succeeded")
}

fn decoded_value(w: &W) -> &Nip19 {
    w.decoded
        .as_ref()
        .expect("decode a value first")
        .as_ref()
        .expect("decoding should have succeeded")
}

#[given(expr = "public key {string}")]
fn given_public_key(w: &mut W, hex: String) {
    w.public_key = Some(PublicKey::from_hex(&hex).expect("valid hex public key"));
}

#[given(expr = "private key {string}")]
fn given_private_key(w: &mut W, hex: String) {
    w.private_key = Some(parse_hex32(&hex));
}

#[given(expr = "event id {string}")]
fn given_event_id(w: &mut W, hex: String) {
    w.event_id = Some(EventId::from_hex(&hex).expect("valid hex event id"));
}

#[given(expr = "{word}'s public key")]
fn given_named_public_key(w: &mut W, name: String) {
    w.public_key = Some(named_key(&name));
}

#[given(expr = "an event of kind {int} by {word}")]
fn given_event(w: &mut W, kind: u16, author: String) {
    w.event = Some(build_event(kind, &author, None));
}

#[given(expr = "an event of kind {int} by {word} with d tag {string}")]
fn given_event_with_d_tag(w: &mut W, kind: u16, author: String, d_tag: String) {
    w.event = Some(build_event(kind, &author, Some(&d_tag)));
}

#[when("the public key is encoded as npub")]
fn encode_npub(w: &mut W) {
    let key = w.public_key.expect("define a public key first");
    w.encoded = Some(encode(&Nip19::Npub(key)));
}

#[when("the private key is encoded as nsec")]
fn encode_nsec(w: &mut W) {
    let key = w.private_key.expect("define a private key first");
    w.encoded = Some(encode(&Nip19::Nsec(key)));
}

#[when("the event id is encoded as note")]
fn encode_note(w: &mut W) {
    let id = w.event_id.expect("define an event id first");
    w.encoded = Some(encode(&Nip19::Note(id)));
}

#[when(expr = "an nprofile is encoded for public key {string} with relays")]
fn encode_nprofile(w: &mut W, hex: String, step: &Step) {
    let value = Nip19::Nprofile {
        public_key: PublicKey::from_hex(&hex).expect("valid hex public key"),
        relays: table_relays(step),
    };
    w.encoded = Some(encode(&value));
}

#[when(
    expr = "an nevent is encoded for event id {string}, author {string}, kind {int}, and relays"
)]
fn encode_nevent(w: &mut W, id_hex: String, author_hex: String, kind: u32, step: &Step) {
    let value = Nip19::Nevent {
        id: EventId::from_hex(&id_hex).expect("valid hex event id"),
        relays: table_relays(step),
        author: Some(PublicKey::from_hex(&author_hex).expect("valid hex public key")),
        kind: Some(kind),
    };
    w.encoded = Some(encode(&value));
}

#[when(
    expr = "an naddr is encoded for identifier {string}, public key {string}, kind {int}, and relays"
)]
fn encode_naddr(w: &mut W, identifier: String, pubkey_hex: String, kind: u32, step: &Step) {
    let value = Nip19::Naddr {
        identifier,
        public_key: PublicKey::from_hex(&pubkey_hex).expect("valid hex public key"),
        kind,
        relays: table_relays(step),
    };
    w.encoded = Some(encode(&value));
}

#[when(expr = "an nrelay is encoded for {string}")]
fn encode_nrelay(w: &mut W, relay: String) {
    w.encoded = Some(encode(&Nip19::Nrelay(relay)));
}

#[when("the event is encoded with Nip19::encode_event and relays")]
fn encode_event_with_relays(w: &mut W, step: &Step) {
    let event = w.event.as_ref().expect("define an event first");
    w.encoded = Some(Nip19::encode_event(event, table_relays(step)));
}

#[when("the public key is encoded with Nip19::encode_pubkey and no relays")]
fn encode_pubkey_no_relays(w: &mut W) {
    let key = w.public_key.expect("define a public key first");
    w.encoded = Some(Nip19::encode_pubkey(&key, Vec::<String>::new()));
}

#[when("the public key is encoded with Nip19::encode_pubkey and relays")]
fn encode_pubkey_with_relays(w: &mut W, step: &Step) {
    let key = w.public_key.expect("define a public key first");
    w.encoded = Some(Nip19::encode_pubkey(&key, table_relays(step)));
}

#[when("that encoded text is decoded")]
fn decode_encoded_text(w: &mut W) {
    let text = encoded_text(w).to_owned();
    w.decoded = Some(decode(&text));
}

#[when(expr = "the text {string} is decoded")]
fn decode_literal_text(w: &mut W, text: String) {
    w.decoded = Some(decode(&text));
}

#[then(expr = "encoding succeeds with {string}")]
fn encoding_succeeds_exact(w: &mut W, expected: String) {
    assert_eq!(encoded_text(w), expected);
}

#[then(expr = "encoding succeeds with prefix {string}")]
fn encoding_succeeds_prefix(w: &mut W, prefix: String) {
    let actual = encoded_text(w);
    assert!(
        actual.starts_with(&prefix),
        "expected prefix {prefix}, got {actual}"
    );
}

#[then(expr = "decoding succeeds as npub with hex public key {string}")]
fn decoded_npub_hex(w: &mut W, expected_hex: String) {
    match decoded_value(w) {
        Nip19::Npub(key) => assert_eq!(key.to_hex(), expected_hex),
        other => panic!("expected Npub, got {other:?}"),
    }
}

#[then(expr = "decoding succeeds as npub for {word}")]
fn decoded_npub_named(w: &mut W, name: String) {
    assert_eq!(decoded_value(w), &Nip19::Npub(named_key(&name)));
}

#[then(expr = "decoding succeeds as nsec with hex private key {string}")]
fn decoded_nsec_hex(w: &mut W, expected_hex: String) {
    match decoded_value(w) {
        Nip19::Nsec(bytes) => assert_eq!(to_hex(bytes), expected_hex),
        other => panic!("expected Nsec, got {other:?}"),
    }
}

#[then(expr = "decoding succeeds as note with hex event id {string}")]
fn decoded_note_hex(w: &mut W, expected_hex: String) {
    match decoded_value(w) {
        Nip19::Note(id) => assert_eq!(id.to_hex(), expected_hex),
        other => panic!("expected Note, got {other:?}"),
    }
}

#[then(expr = "decoding succeeds as nprofile for public key {string} with relays")]
fn decoded_nprofile_hex(w: &mut W, hex: String, step: &Step) {
    assert_eq!(
        decoded_value(w),
        &Nip19::Nprofile {
            public_key: PublicKey::from_hex(&hex).expect("valid hex public key"),
            relays: table_relays(step),
        }
    );
}

#[then(expr = "decoding succeeds as nprofile for {word} with relays")]
fn decoded_nprofile_named(w: &mut W, name: String, step: &Step) {
    assert_eq!(
        decoded_value(w),
        &Nip19::Nprofile {
            public_key: named_key(&name),
            relays: table_relays(step),
        }
    );
}

#[then(
    expr = "decoding succeeds as nevent for event id {string}, author {string}, kind {int}, and relays"
)]
fn decoded_nevent_fields(w: &mut W, id_hex: String, author_hex: String, kind: u32, step: &Step) {
    assert_eq!(
        decoded_value(w),
        &Nip19::Nevent {
            id: EventId::from_hex(&id_hex).expect("valid hex event id"),
            relays: table_relays(step),
            author: Some(PublicKey::from_hex(&author_hex).expect("valid hex public key")),
            kind: Some(kind),
        }
    );
}

#[then("decoding succeeds as nevent for that event with relays")]
fn decoded_nevent_for_event(w: &mut W, step: &Step) {
    let event = w.event.as_ref().expect("define an event first");
    assert_eq!(
        decoded_value(w),
        &Nip19::Nevent {
            id: event.id,
            relays: table_relays(step),
            author: Some(event.pubkey),
            kind: Some(u32::from(event.kind)),
        }
    );
}

#[then(
    expr = "decoding succeeds as naddr for identifier {string}, public key {string}, kind {int}, and relays"
)]
fn decoded_naddr_hex(w: &mut W, identifier: String, pubkey_hex: String, kind: u32, step: &Step) {
    assert_eq!(
        decoded_value(w),
        &Nip19::Naddr {
            identifier,
            public_key: PublicKey::from_hex(&pubkey_hex).expect("valid hex public key"),
            kind,
            relays: table_relays(step),
        }
    );
}

#[then(
    expr = "decoding succeeds as naddr for identifier {string}, author {word}, kind {int}, and relays"
)]
fn decoded_naddr_named(w: &mut W, identifier: String, author: String, kind: u32, step: &Step) {
    assert_eq!(
        decoded_value(w),
        &Nip19::Naddr {
            identifier,
            public_key: named_key(&author),
            kind,
            relays: table_relays(step),
        }
    );
}

#[then(expr = "decoding succeeds as nrelay {string}")]
fn decoded_nrelay(w: &mut W, relay: String) {
    assert_eq!(decoded_value(w), &Nip19::Nrelay(relay));
}

#[then("decoding fails")]
fn decoding_fails(w: &mut W) {
    let result = w.decoded.as_ref().expect("decode a value first");
    assert!(result.is_err(), "expected Err, got {result:?}");
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
