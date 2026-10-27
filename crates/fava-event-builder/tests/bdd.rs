use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, PublicKey, Tag, Timestamp};
use std::collections::BTreeMap;

/// The draft under test and the named events it can tag. Named keys in step arguments and table
/// cells (`alice`, `{alice}`) are deterministic public keys; `{note.id}` is the id of the event
/// named `note`.
#[derive(Debug, Default, World)]
struct W {
    draft: EventBuilder,
    events: BTreeMap<String, Event>,
    finalized: Option<Event>,
}

/// The public key a scenario calls `name`.
fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        "dave" => 4,
        "erin" => 0xee,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

/// Replaces each `{alice}` in `text` with that key's hex, `{alice.upper}` with it in uppercase,
/// `{note.id}` with the id of the event named `note` and `{note.ID}` with that id in uppercase.
fn resolve(text: &str, events: &BTreeMap<String, Event>) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed {");
        resolved.push_str(&rest[..start]);
        let name = &rest[start + 1..end];
        match name.split_once('.') {
            Some((event, "id")) => resolved.push_str(&named_event(events, event).id.to_hex()),
            Some((event, "ID")) => {
                resolved.push_str(&named_event(events, event).id.to_hex().to_uppercase());
            }
            Some((name, "upper")) => resolved.push_str(&key(name).to_hex().to_uppercase()),
            Some(_) => panic!("unknown field in {{{name}}}"),
            None => resolved.push_str(&key(name).to_hex()),
        }
        rest = &rest[end + 1..];
    }
    resolved.push_str(rest);
    resolved
}

fn named_event<'a>(events: &'a BTreeMap<String, Event>, name: &str) -> &'a Event {
    events
        .get(name)
        .unwrap_or_else(|| panic!("no event named {name}"))
}

/// The tags of the step's table, one JSON array per line (Gherkin tables cannot have rows of
/// different widths), with named values resolved.
fn rows(w: &W, step: &Step) -> Vec<Vec<String>> {
    step.table
        .as_ref()
        .expect("the step needs a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("a tag table has one JSON array per row");
            };
            serde_json::from_str(&resolve(cell, &w.events)).expect("a row is a JSON array")
        })
        .collect()
}

#[given("an empty draft")]
fn empty_draft(w: &mut W) {
    w.draft = EventBuilder::new();
}

#[given("a draft loaded from JSON with the tags")]
fn draft_from_json(w: &mut W, step: &Step) {
    w.draft = EventBuilder::from(serde_json::json!({ "kind": 1, "tags": rows(w, step) })).unwrap();
}

#[given(expr = "the event {word} of kind {int} by {word}( with the tags)")]
fn event(w: &mut W, name: String, kind: u16, author: String, step: &Step) {
    let tags = if step.table.is_some() {
        rows(w, step)
    } else {
        Vec::new()
    };
    let event = EventBuilder::from(serde_json::json!({ "kind": kind, "tags": tags }))
        .unwrap()
        .content(name.clone())
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.events.insert(name, event);
}

#[when(expr = "the draft tags the pubkey {word}")]
fn tag_pubkey(w: &mut W, name: String) {
    w.draft = std::mem::take(&mut w.draft).tag_pubkey(key(&name));
}

#[when(expr = "the draft tags the event {word}")]
fn tag_event(w: &mut W, name: String) {
    w.draft = std::mem::take(&mut w.draft).tag_event(named_event(&w.events, &name));
}

#[when(expr = "the draft replies to the event {word}")]
fn reply(w: &mut W, name: String) {
    w.draft = EventBuilder::reply(named_event(&w.events, &name));
}

#[when(expr = "the draft's content is set to {string}")]
fn set_content(w: &mut W, content: String) {
    w.draft = std::mem::take(&mut w.draft).content(content);
}

#[when(expr = "the draft's creation time is set to {int}")]
fn set_created_at(w: &mut W, seconds: u64) {
    w.draft = std::mem::take(&mut w.draft).created_at(Timestamp::from_secs(seconds));
}

#[when(expr = "the draft's kind is set to {int}")]
fn set_kind(w: &mut W, kind: u16) {
    w.draft = std::mem::take(&mut w.draft).kind(kind);
}

#[when("the draft appends the raw tags")]
fn raw_tags(w: &mut W, step: &Step) {
    let tags = rows(w, step)
        .into_iter()
        .map(|row| Tag::parse(row).unwrap());
    w.draft = std::mem::take(&mut w.draft).tags(tags);
}

#[then(expr = "the event {word} has the tags")]
fn event_tags(w: &mut W, name: String, step: &Step) {
    let event = named_event(&w.events, &name);
    let actual: Vec<Vec<String>> = event
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    assert_eq!(actual, rows(w, step));
}

#[then("the draft's tags are")]
fn tags_are(w: &mut W, step: &Step) {
    let shown = serde_json::to_value(&w.draft).unwrap();
    let actual: Vec<Vec<String>> = serde_json::from_value(shown["tags"].clone()).unwrap();
    assert_eq!(actual, rows(w, step));
}

#[then(expr = "the draft finalized for {word} has kind {int} and content {string}")]
fn finalized_has(w: &mut W, author: String, kind: u16, content: String) {
    let event = w.draft.finalize(key(&author)).unwrap();
    assert_eq!((event.kind.as_u16(), &event.content), (kind, &content));
    w.finalized = Some(event);
}

#[then(expr = "the finalized event has the creation time {int}")]
fn finalized_created_at(w: &mut W, seconds: u64) {
    let event = w.finalized.as_ref().expect("finalize the draft first");
    assert_eq!(event.created_at, Timestamp::from_secs(seconds));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
