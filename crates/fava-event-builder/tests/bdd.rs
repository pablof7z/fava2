use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::{EventBuilder, Mention, content};
use fava_nip19::Nip19;
use fava_primitives::{Event, PublicKey, Tag, Timestamp};
use std::collections::BTreeMap;

const NAMES: [&str; 5] = ["alice", "bob", "carol", "dave", "erin"];

/// The draft under test and the named events it can tag. Named keys in step arguments and table
/// cells (`alice`, `{alice}`) are deterministic public keys; `{note.id}` is the id of the event
/// named `note`.
#[derive(Debug, Default, World)]
struct W {
    draft: EventBuilder,
    events: BTreeMap<String, Event>,
    finalized: Option<Event>,
    error: Option<fava_nip19::Error>,
}

/// A named event or else a named key, as a mention.
fn mention<'a>(w: &'a W, name: &str) -> Mention<'a> {
    match w.events.get(name) {
        Some(event) => Mention::from(event),
        None => Mention::from(key(name)),
    }
}

/// The name a scenario gives `key`.
fn key_name(key: &PublicKey) -> &'static str {
    NAMES
        .into_iter()
        .find(|name| self::key(name) == *key)
        .expect("a named key")
}

/// `relays` as the suffix of a decoded value, empty when there are none.
fn relays_suffix(relays: &[String]) -> String {
    if relays.is_empty() {
        String::new()
    } else {
        format!(", relays {relays:?}")
    }
}

/// Each `nostr:` URI of `text` replaced by its decoded value, written with scenario names:
/// `nprofile(alice)`, `nevent(note by alice, kind 1)`, `naddr(30023:bob:intro)`. Relays are listed
/// only when present, so an expected string without them also shows that there are none.
fn decoded(w: &W, text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("nostr:") {
        out.push_str(&rest[..start]);
        let uri = &rest[start + "nostr:".len()..];
        let end = uri
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(uri.len());
        let value = fava_nip19::decode(&uri[..end]).expect("a NIP-19 value");
        out.push_str(&describe(w, &value));
        rest = &uri[end..];
    }
    out.push_str(rest);
    out
}

/// One decoded NIP-19 value written with scenario names.
fn describe(w: &W, value: &Nip19) -> String {
    match value {
        Nip19::Nprofile { public_key, relays } => {
            format!(
                "nprofile({}{})",
                key_name(public_key),
                relays_suffix(relays)
            )
        }
        Nip19::Nevent {
            id,
            relays,
            author,
            kind,
        } => {
            let name = w
                .events
                .iter()
                .find(|(_, event)| event.id == *id)
                .expect("a named event")
                .0;
            format!(
                "nevent({name} by {}, kind {}{})",
                author.as_ref().map_or("nobody", key_name),
                kind.map_or("none".to_owned(), |kind| kind.to_string()),
                relays_suffix(relays)
            )
        }
        Nip19::Naddr {
            identifier,
            public_key,
            kind,
            relays,
        } => format!(
            "naddr({kind}:{}:{identifier}{})",
            key_name(public_key),
            relays_suffix(relays)
        ),
        other => panic!("unexpected {other:?}"),
    }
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

#[given(expr = "the event {word} of kind {int} by {word} with a d tag of {int} bytes")]
fn event_with_long_d(w: &mut W, name: String, kind: u16, author: String, bytes: usize) {
    let event = EventBuilder::new()
        .kind(kind)
        .tag(Tag::identifier("d".repeat(bytes)))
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

/// `content!` needs a literal template, so each template a scenario uses is written out here.
#[when(expr = "the draft's content is {string} with {string}")]
fn set_mentions(w: &mut W, template: String, names: String) {
    let names: Vec<&str> = names.split(", ").filter(|name| !name.is_empty()).collect();
    let m = |index: usize| mention(w, names[index]);
    let content = match template.as_str() {
        "hello {}, checkout this article! {} and this nice event {}" => content!(
            "hello {}, checkout this article! {} and this nice event {}",
            m(0),
            m(1),
            m(2)
        ),
        "{} and {}" => content!("{} and {}", m(0), m(1)),
        "see {}" => content!("see {}", m(0)),
        "{{literal}} {}" => content!("{{literal}} {}", m(0)),
        other => panic!("no step writes the template {other:?}"),
    };
    match content {
        Ok(content) => w.draft = std::mem::take(&mut w.draft).content(content),
        Err(error) => w.error = Some(error),
    }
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

#[then(expr = "the draft's content, with each nostr: URI decoded, is {string}")]
fn content_decoded(w: &mut W, expected: String) {
    let shown = serde_json::to_value(&w.draft).unwrap();
    assert_eq!(decoded(w, shown["content"].as_str().unwrap()), expected);
}

#[then(expr = "the content fails with {string}")]
fn content_fails(w: &mut W, message: String) {
    assert_eq!(
        w.error.take().expect("content! failed").to_string(),
        message
    );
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
