//! Original signed public captures, replayed by native MockTransport at their original URLs.

use std::num::NonZeroUsize;
use std::sync::Arc;

use fava::Fava;
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_primitives::{Event, PublicKey, RelayUrl};
use fava_publications_store_memory::MemoryPublicationStore;
use fava_relay_pools::FavaRelayPools;
use fava_router_app::AppRouter;
use fava_simple_groups::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_MEMBERS, KIND_SIMPLE_GROUP_METADATA,
};
use fava_transport_mock::{MockTransport, Sent};

use crate::bindings::Repl;
use crate::console::{Console, Script, serve_input};
use crate::engine::Bindings;
use crate::run::drive;
use crate::value::{Native, Value};

const F7Z: &str = "fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52";
const FIATJAF: &str = "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d";
const SETTO: &str = "3f11abb2e235da2d4dda5d6deb2f123173476a745a3ca56895a1d0f632a42f40";

fn captures() -> Vec<(&'static str, Event)> {
    macro_rules! capture {
        ($host:literal, $name:literal) => {
            (
                $host,
                serde_json::from_str(include_str!(concat!(
                    "../../showcase/simple-groups-followed/fixtures/",
                    $name,
                    ".jsonl"
                )))
                .unwrap(),
            )
        };
    }
    vec![
        capture!("wss://purplepag.es", "f7z-follows"),
        capture!("wss://purplepag.es", "fiatjaf-follows"),
        capture!("wss://purplepag.es", "setto-bookmarks"),
        capture!("wss://purplepag.es", "fiatjaf-bookmarks"),
        capture!("wss://purplepag.es", "setto-profile"),
        capture!("wss://basspistol.org", "setto-admin-goostublargh"),
        capture!("wss://basspistol.org", "setto-member-goostublargh"),
        capture!("wss://basspistol.org", "goostublargh-metadata"),
        capture!("wss://basspistol.org", "goostublargh-content9"),
        capture!("wss://basspistol.org", "goostublargh-content11"),
        capture!("wss://pyramid.fiatjaf.com", "fiatjaf-admin-oycleloughr"),
        capture!("wss://pyramid.fiatjaf.com", "fiatjaf-member-oycleloughr"),
        capture!("wss://pyramid.fiatjaf.com", "oycleloughr-metadata"),
        capture!("wss://pyramid.fiatjaf.com", "oycleloughr-content9"),
    ]
}

async fn replay(view_as: &str, person: &str, id: &str, host: &str, post: &str) {
    let transport = MockTransport::new();
    let captured = captures();
    let metadata_event = captured
        .iter()
        .find(|(relay, event)| *relay == host && event.kind == KIND_SIMPLE_GROUP_METADATA)
        .unwrap()
        .1
        .clone();
    let admins_event = captured
        .iter()
        .find(|(relay, event)| *relay == host && event.kind == KIND_SIMPLE_GROUP_ADMINS)
        .unwrap()
        .1
        .clone();
    let members_event = captured
        .iter()
        .find(|(relay, event)| *relay == host && event.kind == KIND_SIMPLE_GROUP_MEMBERS)
        .unwrap()
        .1
        .clone();
    let relay_pubkey = metadata_event.pubkey;
    for (host, event) in captured {
        // Ingest is the signature-validation owner; fixtures retain the original signatures.
        transport
            .relay(&RelayUrl::parse(host).unwrap())
            .store([event]);
    }
    let fava = Fava::builder(
        MemoryPublicationStore::new(),
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(20000).unwrap(),
        ))),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers([AppRouter::build([
        RelayUrl::parse("wss://purplepag.es").unwrap()
    ])])
    .build()
    .unwrap();
    let bindings = Bindings::default();
    bindings.bind("fava", Value::Native(Native::Fava(fava)));
    bindings.bind(
        "relay_pubkey",
        Value::Native(Native::PublicKey(relay_pubkey)),
    );
    bindings.bind(
        "metadata_event",
        Value::Native(Native::Event(Box::new(metadata_event))),
    );
    bindings.bind(
        "admins_event",
        Value::Native(Native::Event(Box::new(admins_event))),
    );
    bindings.bind(
        "members_event",
        Value::Native(Native::Event(Box::new(members_event))),
    );
    bindings.bind(
        "view_as",
        Value::Native(Native::PublicKey(PublicKey::from_hex(view_as).unwrap())),
    );
    let script = format!(
        r#"
$group_hosts = ["wss://basspistol.org", "wss://pyramid.fiatjaf.com"]
$indexer_traffic = TrafficLog::new($fava.pool().relay("wss://purplepag.es"))
$basspistol_traffic = TrafficLog::new($fava.pool().relay("wss://basspistol.org"))
$pyramid_traffic = TrafficLog::new($fava.pool().relay("wss://pyramid.fiatjaf.com"))
run!("simple-groups-followed")
wait!($list.live.count != 0)
wait!($feed.events().count != 0)
$handle = SimpleGroup::new("{id}", ["{host}"])
$metadata_queries = $handle.metadata($fava)
assert_eq!($metadata_queries.0.relay, "{host}")
$metadata = $metadata_queries.0.query.start().live()
wait!($metadata != null)
assert_eq!($metadata.event_id, $metadata_event.id)
assert_eq!($metadata.relay_pubkey, $relay_pubkey)
$admin_queries = $handle.admins($fava)
assert_eq!($admin_queries.0.relay, "{host}")
$admins = $admin_queries.0.query.start()
$member_queries = $handle.members($fava)
assert_eq!($member_queries.0.relay, "{host}")
$members = $member_queries.0.query.start()
$discovered = simple_groups_on($fava, "{host}").start()
wait!($admins.live != null)
wait!($members.live != null)
wait!($discovered.live.count != 0)
assert_eq!($admins.live.event_id, $admins_event.id)
assert_eq!($admins.live.relay_pubkey, $relay_pubkey)
assert_ne!($admins.live.admins.count, 0)
assert_eq!($members.live.event_id, $members_event.id)
assert_eq!($members.live.relay_pubkey, $relay_pubkey)
assert_ne!($members.live.members.count, 0)
assert_eq!($admins.live, SimpleGroupAdmins::from_event($admins_event))
assert_eq!($members.live, SimpleGroupMembers::from_event($members_event))
assert_eq!($discovered.live.0.relay_pubkey, $relay_pubkey)
$list.live // output=true
$feed.events() // output=true
"#
    );
    let (console, asks) = Console::new(false);
    let input = Script::new(std::io::Cursor::new(script), crate::syntax::unfinished);
    let server = std::thread::spawn(move || serve_input(input, Vec::new(), Vec::new(), asks));
    let passed = drive::<Repl>(None, None, None, bindings.clone(), None, console).await;
    let (out, err) = server.join().unwrap();
    let out = String::from_utf8(out).unwrap();
    let err = String::from_utf8(err).unwrap();
    assert!(passed, "{out}\n{err}");
    assert!(err.is_empty(), "{err}");
    let widget = bindings
        .read("group_list")
        .expect("bundled command retains its group-list widget");
    let drawn = super::group_list::render_for_test(&widget, 160);
    assert!(drawn.contains("Groups of followed people"), "{drawn}");
    assert!(drawn.contains(id), "attributed group is readable: {drawn}");
    assert!(
        drawn.contains(host.trim_start_matches("wss://")),
        "actual host is readable: {drawn}"
    );
    assert!(
        drawn.contains(&crate::bindings::card::short_id(person)),
        "contributing person is readable: {drawn}"
    );
    let arrays: Vec<Vec<serde_json::Value>> = out
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert!(
        arrays.iter().flatten().any(|row| row["person"] == person
            && row["group"]["id"] == id
            && row["group"]["relays"] == serde_json::json!([host])),
        "exact attributed handle missing: {out}"
    );
    assert!(
        arrays
            .iter()
            .flatten()
            .any(|event| event["id"] == post && event.get("sig").is_some()),
        "original content missing: {out}"
    );
    assert!(
        arrays
            .iter()
            .flatten()
            .any(|row| row.get("metadata") == Some(&serde_json::Value::Null)
                && row.get("person").is_some()
                && row.get("group").is_some()),
        "unknown metadata must retain rows: {out}"
    );
    assert!(
        transport
            .sent()
            .iter()
            .all(|sent| !matches!(sent, Sent::Event { .. })),
        "public view must not publish"
    );
    let host = RelayUrl::parse(host).unwrap();
    assert!(transport.sent().iter().any(|sent| matches!(sent, Sent::Req { relay, filters, .. } if relay == &host && filters.iter().any(|filter| filter.kinds.as_ref().is_some_and(|kinds| kinds.contains(&9))))));
}

#[tokio::test]
async fn original_public_fiatjaf_followed_groups_list_and_feed() {
    replay(
        FIATJAF,
        SETTO,
        "goostublargh",
        "wss://basspistol.org",
        "30d1eeeeac6d2b3e672842d028212e7a0a6e5ad76e88c2c3db6b5096a4376605",
    )
    .await;
}

#[tokio::test]
async fn original_public_f7z_followed_groups_list_and_feed() {
    replay(
        F7Z,
        FIATJAF,
        "oycleloughr",
        "wss://pyramid.fiatjaf.com",
        "ae14759ca862bcebf10019d962a02c46e99ebb39632de08b17b9352e1e580a82",
    )
    .await;
}

#[tokio::test]
async fn absent_view_input_uses_live_current_account_across_login_logout_and_switch() {
    use fava_event_builder::EventBuilder;
    use fava_primitives::{Tag, Timestamp};
    use fava_test_support::TestAccount;

    let transport = MockTransport::new();
    let indexer = RelayUrl::parse("wss://account-indexer.example").unwrap();
    let host = RelayUrl::parse("wss://account-groups.example").unwrap();
    let alice = TestAccount::new("repl-current-alice");
    let bob = TestAccount::new("repl-current-bob");
    let peer_a = TestAccount::new("repl-current-peer-a");
    let peer_b = TestAccount::new("repl-current-peer-b");
    for (account, person, room, content) in [
        (&alice, &peer_a, "account-a", "account-a-content"),
        (&bob, &peer_b, "account-b", "account-b-content"),
    ] {
        let follows = EventBuilder::new()
            .kind(3)
            .created_at(Timestamp::from_secs(1))
            .tag(Tag::parse(["p".to_owned(), person.public_key().to_hex()]).unwrap())
            .finalize(account.public_key())
            .unwrap();
        let saved = EventBuilder::new()
            .kind(10009)
            .created_at(Timestamp::from_secs(1))
            .tag(Tag::parse(["group", room, host.as_str()]).unwrap())
            .finalize(person.public_key())
            .unwrap();
        transport
            .relay(&indexer)
            .store([account.sign(follows).await, person.sign(saved).await]);
        let post = EventBuilder::new()
            .kind(9)
            .created_at(Timestamp::from_secs(1))
            .tag(Tag::parse(["h", room]).unwrap())
            .set_content(content)
            .finalize(person.public_key())
            .unwrap();
        transport.relay(&host).store([person.sign(post).await]);
    }
    let fava = Fava::builder(
        MemoryPublicationStore::new(),
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(1000).unwrap(),
        ))),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers([AppRouter::build([indexer])])
    .build()
    .unwrap();
    let bindings = Bindings::default();
    bindings.bind("fava", Value::Native(Native::Fava(fava)));
    bindings.bind(
        "alice_signer",
        Value::Native(Native::Signer(alice.signer().as_ref().clone())),
    );
    bindings.bind(
        "bob_signer",
        Value::Native(Native::Signer(bob.signer().as_ref().clone())),
    );
    bindings.bind(
        "peer_a",
        Value::Native(Native::PublicKey(peer_a.public_key())),
    );
    bindings.bind(
        "peer_b",
        Value::Native(Native::PublicKey(peer_b.public_key())),
    );
    assert!(bindings.get("view_as").is_none());
    let script = r#"
$group_hosts = ["wss://account-groups.example"]
run!("simple-groups-followed")
assert_eq!($view_as, null)
assert_eq!($list.live.count, 0)
assert_eq!($feed.events().count, 0)
$fava.log_in($alice_signer)
wait!($list.live.count == 1)
wait!($feed.events().count == 1)
assert_eq!($view_as, $alice_signer.public_key())
assert_eq!($list.live.0.person, $peer_a)
assert_eq!($list.live.0.group.id(), "account-a")
assert_eq!($list.live.0.metadata, null)
assert_eq!($feed.events().0.content, "account-a-content")
$fava.log_out()
wait!($list.live.count == 0)
wait!($feed.events().count == 0)
assert_eq!($view_as, null)
$fava.log_in($bob_signer)
wait!($list.live.count == 1)
wait!($feed.events().count == 1)
assert_eq!($view_as, $bob_signer.public_key())
assert_eq!($list.live.0.person, $peer_b)
assert_eq!($list.live.0.group.id(), "account-b")
assert_eq!($feed.events().0.content, "account-b-content")
"#;
    let (console, asks) = Console::new(false);
    let input = Script::new(std::io::Cursor::new(script), crate::syntax::unfinished);
    let server = std::thread::spawn(move || serve_input(input, Vec::new(), Vec::new(), asks));
    let passed = drive::<Repl>(None, None, None, bindings.clone(), None, console).await;
    let (out, err) = server.join().unwrap();
    assert!(
        passed,
        "{}\n{}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    assert!(err.is_empty());
    let Value::Native(Native::Live(view)) = bindings.read("view_as").unwrap() else {
        panic!("current account input became a snapshot")
    };
    assert!(view.live::<Option<PublicKey>>().is_some());
    assert!(
        transport
            .sent()
            .iter()
            .all(|sent| !matches!(sent, Sent::Event { .. }))
    );
}
