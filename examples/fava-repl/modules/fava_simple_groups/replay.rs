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
    for (host, event) in captures() {
        // Ingest is the signature-validation owner; fixtures retain the original signatures.
        transport
            .relay(&RelayUrl::parse(host).unwrap())
            .store([event]);
    }
    let fava = Fava::new(
        MemoryPublicationStore::new(),
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(20000).unwrap(),
        ))),
        FavaRelayPools::builder(Arc::new(transport.clone())),
        [AppRouter::build([
            RelayUrl::parse("wss://purplepag.es").unwrap()
        ])],
    )
    .unwrap();
    let bindings = Bindings::default();
    bindings.bind("fava", Value::Native(Native::Fava(fava)));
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
$metadata = $handle.metadata($fava)
wait!($metadata != null)
$admin_queries = $handle.admins($fava)
$admins = $admin_queries.0.query.start()
$member_queries = $handle.members($fava)
$members = $member_queries.0.query.start()
$discovered = simple_groups_on($fava, "{host}").start()
wait!($admins.live.count != 0)
wait!($members.live.count != 0)
wait!($discovered.live.count != 0)
$list.live
$feed.events()
"#
    );
    let (console, asks) = Console::new(false);
    let input = Script::new(std::io::Cursor::new(script), crate::syntax::unfinished);
    let server = std::thread::spawn(move || serve_input(input, Vec::new(), Vec::new(), asks));
    let passed = drive::<Repl>(None, bindings.clone(), None, console).await;
    let (out, err) = server.join().unwrap();
    let out = String::from_utf8(out).unwrap();
    let err = String::from_utf8(err).unwrap();
    assert!(passed, "{out}\n{err}");
    assert!(err.is_empty(), "{err}");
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
