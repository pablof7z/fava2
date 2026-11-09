use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{Coordinate, Event, EventId, PublicKey, Tag};
use fava_simple_groups::{SimpleGroup, SimpleGroupMetadata};
use fava_test_support::TestAccount;

#[derive(Debug, Default, World)]
struct W {
    group: Option<SimpleGroup>,
    draft: EventBuilder,
}

fn bob() -> PublicKey {
    TestAccount::new("bob").public_key()
}

fn event_id() -> EventId {
    EventId::from_byte_array([7; 32])
}

fn address() -> Coordinate {
    Coordinate::new(30023, bob()).identifier("article")
}

#[given(expr = "a simple group {word}")]
fn selected_group(w: &mut W, id: String) {
    w.group = Some(SimpleGroup::new(id, ["wss://groups.example"]).unwrap());
}

#[when(expr = "I prepare its {word} draft")]
fn prepare(w: &mut W, action: String) {
    let group = w.group.as_ref().unwrap();
    w.draft = match action.as_str() {
        "put-user" => group.put_user(bob(), ["moderator", "gardener"]),
        "remove-user" => group.remove_user(bob()),
        "edit-metadata" => group
            .edit_metadata(None)
            .name(Some("Pizza Lovers".into()))
            .into(),
        "delete-event" => group.delete_event(event_id()),
        "create-group" => group.create_group(),
        "delete-group" => group.delete_group(),
        "create-invite" => group.create_invite("welcome"),
        "update-pin-list" => group.update_pin_list([event_id().into(), address().into()]),
        "clear-pins" => group.update_pin_list([]),
        "join" => group.join_request(None),
        "join-with-code" => group.join_request(Some("welcome")),
        "leave" => group.leave_request(),
        _ => panic!("unknown action: {action}"),
    };
}

#[then(expr = "its event kind is {int}")]
fn event_kind(w: &mut W, kind: u16) {
    assert_eq!(event(w).kind, kind);
}

fn event(w: &W) -> Event {
    w.draft
        .clone()
        .finalize(TestAccount::new("author").public_key())
        .unwrap()
}

#[then("its rows are")]
fn rows(w: &mut W, step: &Step) {
    let expected: Vec<Tag> = step
        .table
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|cells| {
            let rows = cells[0]
                .replace("{bob}", &bob().to_hex())
                .replace("{event}", &event_id().to_hex())
                .replace("{address}", &address().to_string());
            let values: Vec<String> = serde_json::from_str(&rows).unwrap();
            Tag::parse(values).unwrap()
        })
        .collect();
    assert_eq!(event(w).tags.as_slice(), expected);
}

#[given("the metadata has an unknown row and ordered children")]
fn metadata(w: &mut W) {
    let current = EventBuilder::new()
        .kind(39000)
        .add_tags([
            Tag::custom("d", ["pizza"]),
            Tag::custom("child", ["second"]),
            Tag::custom("x", ["keep"]),
            Tag::custom("child", ["first"]),
        ])
        .finalize(bob())
        .unwrap();
    let metadata = SimpleGroupMetadata::from_event(&current).unwrap();
    w.draft = w
        .group
        .as_ref()
        .unwrap()
        .edit_metadata(Some(&metadata))
        .name(Some("New name".into()))
        .into();
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
