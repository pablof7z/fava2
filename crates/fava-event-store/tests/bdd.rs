use cucumber::{World, given, then, when};
use fava_test_support::{actor, note};

#[derive(Debug, Default, World)]
struct W {
    keys: Option<nostr::prelude::Keys>,
    event: Option<fava_event_model::Event>,
}

#[given(expr = "actor {string}")]
fn actor_named(w: &mut W, name: String) {
    w.keys = Some(actor(&name));
}

#[when(expr = "she signs a note {string}")]
fn signs_note(w: &mut W, content: String) {
    w.event = Some(note(w.keys.as_ref().unwrap(), &content, 1));
}

#[then(expr = "the note verifies and has content {string}")]
fn note_verifies(w: &mut W, content: String) {
    let event = w.event.as_ref().unwrap();
    assert!(event.to_signed_event().unwrap().verify().is_ok());
    assert_eq!(event.content, content);
}

#[tokio::main]
async fn main() {
    // Read at runtime: Bazel runs the test in its runfiles tree, where this resolves too.
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
