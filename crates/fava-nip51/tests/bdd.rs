use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::{BuildError, Encryptor, EventBuilder, EventBuilderExt};
use fava_nip51::List;
use fava_primitives::{Decrypted, Event, PublicKey, Tag, Timestamp};

/// Deterministic test encryptor for self-encrypted NIP-51 content (`peer == None`).
struct Seal(PublicKey);

impl Encryptor for Seal {
    type Error = ();

    async fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> Result<(PublicKey, String), ()> {
        assert_eq!(peer, None, "a list encrypts to its author");
        Ok((self.0, format!("sealed:{plaintext}")))
    }
}

fn unseal(event: Event) -> Decrypted {
    let plaintext = event
        .content
        .strip_prefix("sealed:")
        .expect("encrypted content sealed by Seal")
        .to_owned();
    Decrypted { event, plaintext }
}

/// The list draft, existing event fixtures, and latest finalization outcome.
#[derive(Debug, Default, World)]
struct W {
    list: List,
    existing: Option<Event>,
    existing_decrypted: Option<Decrypted>,
    finalized: Option<Result<Event, BuildError>>,
}

/// Deterministic public key for scenario names.
fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        "dave" => 4,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

/// Replaces `{alice}`-style placeholders with that key's lowercase hex.
fn resolve(text: &str) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed {");
        resolved.push_str(&rest[..start]);
        let name = &rest[start + 1..end];
        resolved.push_str(&key(name).to_hex());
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
        .expect("the step needs a table")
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

fn table_rows(step: &Step) -> Vec<Vec<String>> {
    table_tags(step)
        .into_iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect()
}

fn finalized_event(w: &W) -> &Event {
    w.finalized
        .as_ref()
        .expect("finalize the list first")
        .as_ref()
        .expect("finalizing should have succeeded")
}

#[given("an empty list")]
fn empty_list(w: &mut W) {
    w.list = List::new();
}

#[given(expr = "an empty list of kind {int}")]
fn empty_list_of_kind(w: &mut W, kind: u16) {
    w.list = List::new().kind(kind);
}

#[given(expr = "an existing event of kind {int} by {word} at creation time {int} with public tags")]
fn existing_event_at_time(w: &mut W, kind: u16, author: String, seconds: u64, step: &Step) {
    let event = EventBuilder::new()
        .kind(kind)
        .add_tags(table_tags(step))
        .created_at(Timestamp::from_secs(seconds))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(expr = "an existing event of kind {int} by {word} with content {string} and public tags")]
fn existing_event_with_content(w: &mut W, kind: u16, author: String, content: String, step: &Step) {
    let event = EventBuilder::new()
        .kind(kind)
        .add_tags(table_tags(step))
        .set_content(content)
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(expr = "an existing decrypted event of kind {int} by {word} with public tags")]
fn existing_decrypted_event(w: &mut W, kind: u16, author: String, step: &Step) {
    let event = EventBuilder::new()
        .kind(kind)
        .add_tags(table_tags(step))
        .set_content("sealed:[]")
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.existing_decrypted = Some(Decrypted {
        event,
        plaintext: "[]".to_owned(),
    });
}

#[given(
    expr = "an existing decrypted event of kind {int} by {word} with ciphertext {string} and public tags"
)]
fn existing_decrypted_event_with_ciphertext(
    w: &mut W,
    kind: u16,
    author: String,
    ciphertext: String,
    step: &Step,
) {
    let event = EventBuilder::new()
        .kind(kind)
        .add_tags(table_tags(step))
        .set_content(ciphertext)
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.existing_decrypted = Some(Decrypted {
        event,
        plaintext: "[]".to_owned(),
    });
}

#[given("that existing decrypted event has private items")]
fn existing_decrypted_private_items(w: &mut W, step: &Step) {
    let decrypted = w
        .existing_decrypted
        .as_mut()
        .expect("define an existing decrypted event first");
    decrypted.plaintext = serde_json::to_string(&table_rows(step)).unwrap();
}

#[when("a list starts from that event")]
fn list_from_event(w: &mut W) {
    let event = w.existing.as_ref().expect("define an existing event first");
    w.list = List::from(event);
}

#[when("a list starts from that decrypted event")]
fn list_from_decrypted(w: &mut W) {
    let decrypted = w
        .existing_decrypted
        .as_ref()
        .expect("define an existing decrypted event first");
    w.list = List::from(decrypted);
}

#[when(expr = "the list kind is set to {int}")]
fn set_kind(w: &mut W, kind: u16) {
    w.list = std::mem::take(&mut w.list).kind(kind);
}

#[when(expr = "the list creation time is set to {int}")]
fn set_created_at(w: &mut W, seconds: u64) {
    w.list = std::mem::take(&mut w.list).created_at(Timestamp::from_secs(seconds));
}

#[when("the list adds the public items")]
fn add_public_items(w: &mut W, step: &Step) {
    for tag in table_tags(step) {
        w.list = std::mem::take(&mut w.list).add_item(tag);
    }
}

#[when(expr = "the list removes the public item {string}")]
fn remove_public_item(w: &mut W, tag: String) {
    w.list = std::mem::take(&mut w.list).remove_item(parse_tag(&tag));
}

#[when("the list adds the private items")]
fn add_private_items(w: &mut W, step: &Step) {
    for tag in table_tags(step) {
        w.list = std::mem::take(&mut w.list).add_private_item(tag);
    }
}

#[when(expr = "the list removes the private item {string}")]
fn remove_private_item(w: &mut W, tag: String) {
    w.list = std::mem::take(&mut w.list).remove_private_item(parse_tag(&tag));
}

#[when(expr = "the list is encrypted for {word}")]
async fn encrypt_list(w: &mut W, author: String) {
    w.list = std::mem::take(&mut w.list)
        .encrypt(&Seal(key(&author)))
        .await
        .expect("test encryptor succeeds");
}

#[when(expr = "the list is finalized for {word}")]
fn finalize_list(w: &mut W, author: String) {
    w.finalized = Some(EventBuilder::from(w.list.clone()).finalize(key(&author)));
}

#[then("finalizing succeeds")]
fn finalizing_succeeds(w: &mut W) {
    let result = w.finalized.as_ref().expect("finalize the list first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("finalizing fails as unencrypted")]
fn finalizing_fails_unencrypted(w: &mut W) {
    let result = w.finalized.as_ref().expect("finalize the list first");
    assert_eq!(result, &Err(BuildError::Unencrypted));
}

#[then(expr = "the finalized event has kind {int}")]
fn finalized_kind(w: &mut W, kind: u16) {
    assert_eq!(finalized_event(w).kind, kind);
}

#[then(expr = "the finalized event has creation time {int}")]
fn finalized_created_at(w: &mut W, seconds: u64) {
    assert_eq!(finalized_event(w).created_at, Timestamp::from_secs(seconds));
}

#[then("the finalized event has a different id and creation time from the existing event")]
fn finalized_fresh_metadata(w: &mut W) {
    let existing = w.existing.as_ref().expect("define an existing event first");
    let event = finalized_event(w);
    assert_ne!(event.id, existing.id);
    assert_ne!(event.created_at, existing.created_at);
}

#[then("the finalized event has empty content")]
fn finalized_empty_content(w: &mut W) {
    assert_eq!(finalized_event(w).content, "");
}

#[then(expr = "the finalized event has content {string}")]
fn finalized_content(w: &mut W, expected: String) {
    assert_eq!(finalized_event(w).content, expected);
}

#[then("the finalized event's public tags are")]
fn finalized_public_tags(w: &mut W, step: &Step) {
    let actual: Vec<Vec<String>> = finalized_event(w)
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    assert_eq!(actual, table_rows(step));
}

#[then("reading the decrypted finalized event returns the private items")]
fn decrypted_private_items(w: &mut W, step: &Step) {
    let decrypted = unseal(finalized_event(w).clone());
    let actual: Vec<Vec<String>> = List::from(&decrypted)
        .private_items()
        .expect("decrypted private items should be known")
        .into_iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    assert_eq!(actual, table_rows(step));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
