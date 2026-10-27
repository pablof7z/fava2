use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::EventBuilder;
use fava_primitives::{PublicKey, Tag};

/// The draft under test. Named keys in step arguments and table cells (`alice`, `{alice}`) are
/// deterministic public keys.
#[derive(Debug, Default, World)]
struct W {
    draft: EventBuilder,
}

/// The public key a scenario calls `name`.
fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

/// Replaces each `{name}` in `text` with that key's hex.
fn resolve(text: &str) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed {");
        resolved.push_str(&rest[..start]);
        resolved.push_str(&key(&rest[start + 1..end]).to_hex());
        rest = &rest[end + 1..];
    }
    resolved.push_str(rest);
    resolved
}

/// The rows of the step's table, with named values resolved.
fn rows(step: &Step) -> Vec<Vec<String>> {
    step.table
        .as_ref()
        .expect("the step needs a table")
        .rows
        .iter()
        .map(|row| row.iter().map(|cell| resolve(cell)).collect())
        .collect()
}

#[given("an empty draft")]
fn empty_draft(w: &mut W) {
    w.draft = EventBuilder::new();
}

#[given("a draft loaded from JSON with the tags")]
fn draft_from_json(w: &mut W, step: &Step) {
    w.draft = EventBuilder::from(serde_json::json!({ "kind": 1, "tags": rows(step) })).unwrap();
}

#[when(expr = "the draft tags the pubkey {word}")]
fn tag_pubkey(w: &mut W, name: String) {
    w.draft = std::mem::take(&mut w.draft).tag_pubkey(key(&name));
}

#[when("the draft appends the raw tags")]
fn raw_tags(w: &mut W, step: &Step) {
    let tags = rows(step).into_iter().map(|row| Tag::parse(row).unwrap());
    w.draft = std::mem::take(&mut w.draft).tags(tags);
}

#[then("the draft's tags are")]
fn tags_are(w: &mut W, step: &Step) {
    let shown = serde_json::to_value(&w.draft).unwrap();
    let actual: Vec<Vec<String>> = serde_json::from_value(shown["tags"].clone()).unwrap();
    assert_eq!(actual, rows(step));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
