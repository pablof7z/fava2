use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava::{By, Fava, PreparedRouter, Seen, Signer, Subscription, ValueSubscription};
use fava_event_builder::EventBuilder;
use fava_live::{Live, Value};
use fava_napplets::{
    FavaNapplets, KIND_NAPPLET_NAMED, KIND_NAPPLET_ROOT, KIND_NAPPLET_SNAPSHOT, NappletKind,
    NappletManifest, NappletRef, manifest_filter,
};
use fava_primitives::{
    Coordinate, Event, KIND_EVENT_DELETION, KIND_TEXT_NOTE, ParseError, PublicKey, RelayUrl, Tag,
    Timestamp,
};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

const HASH_V1: &str = "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99";
const HASH_V2: &str = "ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a";
const HASH_V3: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct NoStore;

impl PublicationStore for NoStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

struct FixedRelay(RelayUrl);

impl fava_routing::Router for FixedRelay {
    fn open(&self, request: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
        let filters = request
            .as_read()
            .map(|read| read.filters().to_vec())
            .unwrap_or_default();
        Box::new(FixedRelayWork(self.0.clone(), filters))
    }
}

struct FixedRelayWork(RelayUrl, Vec<fava_primitives::FilterSnapshot>);

impl fava_routing::RouterWork for FixedRelayWork {
    fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
        fava_routing::RouterObservation {
            destinations: vec![fava_routing::Destination {
                relay: self.0.clone(),
                filters: self.1.clone(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        }
    }
}

struct ManifestWatch {
    _sub: ValueSubscription<NappletManifest>,
    live: Live<BTreeSet<NappletManifest>>,
}

struct SortedWatch {
    _sub: ValueSubscription<NappletManifest, Vec<(NappletManifest, Seen)>>,
    live: Live<Vec<(NappletManifest, Seen)>>,
}

#[derive(Default, World)]
struct W {
    event: Option<Event>,
    decoded: Option<Result<NappletManifest, ParseError>>,
    invalid_results: Vec<(String, Result<NappletManifest, ParseError>)>,
    shell_capabilities: Vec<String>,

    fava: Option<Fava>,
    transport: Option<MockTransport>,
    snapshot_event: Option<Event>,
    snapshot_sub_id: Option<String>,
    primary_watch: Option<ManifestWatch>,
    named_watches: BTreeMap<String, ManifestWatch>,
    named_events: BTreeMap<String, Event>,
    deletion_sub: Option<Subscription>,
    offline_ref: Option<NappletRef>,
    reactive_authors: Option<Value<BTreeSet<PublicKey>>>,
    discovery_watch: Option<SortedWatch>,
}

impl fmt::Debug for W {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("W").finish_non_exhaustive()
    }
}

fn account(name: &str) -> TestAccount {
    TestAccount::new(name)
}

fn pubkey(name: &str) -> PublicKey {
    account(name).public_key()
}

fn resolve_placeholders(text: &str) -> String {
    let mut resolved = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let end = start + rest[start..].find('}').expect("unclosed placeholder");
        resolved.push_str(&rest[..start]);
        let name = &rest[start + 1..end];
        resolved.push_str(&pubkey(name).to_hex());
        rest = &rest[end + 1..];
    }
    resolved.push_str(rest);
    resolved
}

fn hash_fixture(name: &str) -> &'static str {
    match name {
        "v1" => HASH_V1,
        "v2" => HASH_V2,
        "v3" => HASH_V3,
        other => panic!("unknown hash fixture {other}"),
    }
}

fn parse_csv(text: &str) -> Vec<String> {
    if text.trim().is_empty() {
        return Vec::new();
    }
    text.split(',').map(|item| item.trim().to_owned()).collect()
}

fn decoded_manifest(w: &W) -> &NappletManifest {
    w.decoded
        .as_ref()
        .expect("decode the event first")
        .as_ref()
        .expect("decoding should have succeeded")
}

fn make_fava(relay: Option<&RelayUrl>) -> (Fava, MockTransport) {
    let transport = MockTransport::new();
    let routers: Vec<PreparedRouter> = relay
        .map(|url| {
            let url = url.clone();
            vec![PreparedRouter::new(move |_| FixedRelay(url.clone()))]
        })
        .unwrap_or_default();
    let fava = Fava::builder(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers(routers)
    .build()
    .unwrap();
    (fava, transport)
}

async fn sign_manifest(
    account: &TestAccount,
    kind: u16,
    d: Option<&str>,
    hash: Option<&str>,
    title: &str,
    at: u64,
) -> Event {
    let mut builder = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(at))
        .set_content(format!("Description for {title}"))
        .tag(Tag::custom("title", [title]));
    if let Some(d) = d {
        builder = builder.tag(Tag::identifier(d));
    }
    if let Some(hash) = hash {
        builder = builder.tag(Tag::custom("x", [hash]));
    }
    account.signer().sign(builder).await.unwrap()
}

async fn wait_until(mut predicate: impl FnMut() -> bool, message: &str) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !predicate() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect(message);
}

#[given(expr = "a kind {int} manifest event by {word} with description {string} and tags")]
fn manifest_event_with_tags(
    w: &mut W,
    kind: u16,
    author: String,
    description: String,
    step: &Step,
) {
    let author_key = pubkey(&author);
    let rows = &step
        .table
        .as_ref()
        .expect("the step needs a tag table")
        .rows;
    let mut builder = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(1_000))
        .set_content(description);
    for row in rows {
        let mut fields: Vec<String> = row
            .iter()
            .map(|cell| resolve_placeholders(cell.trim()))
            .collect();
        while fields.last().is_some_and(String::is_empty) {
            fields.pop();
        }
        builder = builder.tag(Tag::parse(fields).expect("valid tag row"));
    }
    w.event = Some(builder.finalize(author_key).unwrap());
}

#[when("the event is decoded as a napplet manifest")]
fn decode_event(w: &mut W) {
    let event = w.event.as_ref().expect("define a manifest event first");
    w.decoded = Some(NappletManifest::from_event(event));
}

#[when("the following invalid manifest cases are decoded")]
fn decode_invalid_cases(w: &mut W, step: &Step) {
    let author = pubkey("alice");
    let rows = &step.table.as_ref().expect("the step needs a table").rows;
    w.invalid_results.clear();
    for row in rows.iter().skip(1) {
        let case_name = row[0].trim().to_owned();
        let kind: u16 = row[1].trim().parse().expect("numeric kind");
        let d_value = row[2].trim();
        let x_value = row[3].trim();
        let mut builder = EventBuilder::new()
            .kind(kind)
            .created_at(Timestamp::from_secs(1_000))
            .set_content("Invalid manifest");
        if !d_value.is_empty() {
            builder = builder.tag(Tag::identifier(d_value));
        }
        if !x_value.is_empty() {
            builder = builder.tag(Tag::custom("x", [x_value]));
        }
        let event = builder.finalize(author).unwrap();
        w.invalid_results
            .push((case_name, NappletManifest::from_event(&event)));
    }
}

#[then("decoding succeeds")]
fn decoding_succeeds(w: &mut W) {
    let result = w.decoded.as_ref().expect("decode the event first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("every invalid manifest case is rejected with a parse error")]
fn every_invalid_rejected(w: &mut W) {
    assert!(!w.invalid_results.is_empty());
    for (case_name, result) in &w.invalid_results {
        assert!(
            result.is_err(),
            "expected invalid case '{case_name}' to fail, got {result:?}"
        );
    }
}

#[then(expr = "the decoded manifest has kind {string}")]
fn decoded_kind(w: &mut W, expected: String) {
    let expected = match expected.as_str() {
        "snapshot" => NappletKind::Snapshot,
        "root" => NappletKind::Root,
        "named" => NappletKind::Named,
        other => panic!("unknown manifest kind {other}"),
    };
    assert_eq!(decoded_manifest(w).kind, expected);
}

#[then(expr = "the decoded manifest has identifier {string}")]
fn decoded_identifier(w: &mut W, expected: String) {
    assert_eq!(
        decoded_manifest(w).identifier.as_deref(),
        Some(expected.as_str())
    );
}

#[then("the decoded manifest has no identifier")]
fn decoded_no_identifier(w: &mut W) {
    assert_eq!(decoded_manifest(w).identifier, None);
}

#[then(expr = "the decoded manifest has artifact hash {string}")]
fn decoded_artifact_hash(w: &mut W, expected: String) {
    assert_eq!(decoded_manifest(w).artifact_hash, expected);
}

#[then(expr = "the decoded manifest has title {string}")]
fn decoded_title(w: &mut W, expected: String) {
    assert_eq!(
        decoded_manifest(w).title.as_deref(),
        Some(expected.as_str())
    );
}

#[then(expr = "the decoded manifest has description {string}")]
fn decoded_description(w: &mut W, expected: String) {
    assert_eq!(decoded_manifest(w).description, expected);
}

#[then(expr = "the decoded manifest has required capabilities {string}")]
fn decoded_required_caps(w: &mut W, expected: String) {
    assert_eq!(
        decoded_manifest(w).required_capabilities,
        parse_csv(&expected)
    );
}

#[then(expr = "the decoded manifest has optional capabilities {string}")]
fn decoded_optional_caps(w: &mut W, expected: String) {
    assert_eq!(
        decoded_manifest(w).optional_capabilities,
        parse_csv(&expected)
    );
}

#[then(expr = "the decoded manifest has archetypes {string}")]
fn decoded_archetypes(w: &mut W, expected: String) {
    assert_eq!(decoded_manifest(w).archetypes, parse_csv(&expected));
}

#[then(expr = "the decoded manifest advertises intent {string} with params {string}")]
fn decoded_intent(w: &mut W, identity: String, params: String) {
    let intent = decoded_manifest(w)
        .intents
        .iter()
        .find(|intent| intent.identity == identity)
        .expect("expected advertised intent");
    assert_eq!(intent.params, parse_csv(&params));
}

#[then(expr = "the decoded manifest has Blossom server hints {string}")]
fn decoded_servers(w: &mut W, expected: String) {
    assert_eq!(decoded_manifest(w).servers, parse_csv(&expected));
}

#[then(expr = "the decoded manifest has an icon with hash {string} and MIME {string}")]
fn decoded_icon(w: &mut W, hash: String, mime: String) {
    let icon = decoded_manifest(w)
        .icon
        .as_ref()
        .expect("expected decoded icon");
    assert_eq!(icon.sha256, hash);
    assert_eq!(icon.mime_type, mime);
}

#[then(expr = "the decoded manifest has {int} screenshot and a preview video")]
fn decoded_media(w: &mut W, count: usize) {
    let manifest = decoded_manifest(w);
    assert_eq!(manifest.screenshots.len(), count);
    assert!(manifest.preview.is_some());
}

#[then(expr = "the decoded manifest has source {string} and commit {string} and a source archive")]
fn decoded_source(w: &mut W, source: String, commit: String) {
    let manifest = decoded_manifest(w);
    assert_eq!(manifest.source.as_deref(), Some(source.as_str()));
    assert_eq!(manifest.source_commit.as_deref(), Some(commit.as_str()));
    assert!(manifest.source_archive.is_some());
}

#[then(expr = "the decoded manifest preserves all {int} original tags")]
fn decoded_tag_count(w: &mut W, count: usize) {
    assert_eq!(decoded_manifest(w).tags.len(), count);
}

#[then(expr = "the decoded manifest has parent coordinate {string}")]
fn decoded_parent(w: &mut W, expected: String) {
    let expected: Coordinate = resolve_placeholders(&expected).parse().unwrap();
    assert_eq!(decoded_manifest(w).parent, Some(expected));
}

#[then(expr = "the decoded manifest has root coordinate {string}")]
fn decoded_root(w: &mut W, expected: String) {
    let expected: Coordinate = resolve_placeholders(&expected).parse().unwrap();
    assert_eq!(decoded_manifest(w).root, Some(expected));
}

#[then("the decoded manifest has no icon, no screenshots, and no source")]
fn decoded_no_optional_media_or_source(w: &mut W) {
    let manifest = decoded_manifest(w);
    assert_eq!(manifest.icon, None);
    assert!(manifest.screenshots.is_empty());
    assert_eq!(manifest.source, None);
}

#[then(expr = "the decoded manifest retains the raw tag {string} with value {string}")]
fn decoded_retains_raw_tag(w: &mut W, name: String, value: String) {
    assert!(
        decoded_manifest(w)
            .tags
            .iter()
            .any(|tag| tag.kind() == name && tag.content() == Some(value.as_str())),
        "expected raw tag [{name}, {value}] to be preserved"
    );
}

#[when(expr = "compatibility is checked against shell capabilities {string}")]
fn set_shell_capabilities(w: &mut W, caps: String) {
    w.shell_capabilities = parse_csv(&caps);
}

#[then("the manifest is reported as supported")]
fn manifest_is_supported(w: &mut W) {
    assert!(decoded_manifest(w).is_supported_by(&w.shell_capabilities));
}

#[then("the manifest is reported as unsupported")]
fn manifest_is_unsupported(w: &mut W) {
    assert!(!decoded_manifest(w).is_supported_by(&w.shell_capabilities));
}

#[then("no required capabilities are missing")]
fn no_missing_capabilities(w: &mut W) {
    assert!(
        decoded_manifest(w)
            .missing_capabilities(&w.shell_capabilities)
            .is_empty()
    );
}

#[then(expr = "the missing required capabilities are {string}")]
fn missing_capabilities_are(w: &mut W, expected: String) {
    let actual: Vec<String> = decoded_manifest(w)
        .missing_capabilities(&w.shell_capabilities)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(actual, parse_csv(&expected));
}

#[then(expr = "the exposed capabilities are {string}")]
fn exposed_capabilities_are(w: &mut W, expected: String) {
    let actual: Vec<String> = decoded_manifest(w)
        .exposed_capabilities(&w.shell_capabilities)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(actual, parse_csv(&expected));
}

#[given("a fava client with no default router")]
fn fava_no_router(w: &mut W) {
    let (fava, transport) = make_fava(None);
    w.fava = Some(fava);
    w.transport = Some(transport);
}

#[given(expr = "a fava client routed to relay {string}")]
fn fava_routed_to_relay(w: &mut W, relay: String) {
    let url = RelayUrl::parse(&relay).unwrap();
    let (fava, transport) = make_fava(Some(&url));
    w.fava = Some(fava);
    w.transport = Some(transport);
}

#[given(
    expr = "relay {string} stores a kind 5129 snapshot manifest by {word} titled {string} with hash {word} at time {int}"
)]
async fn relay_stores_snapshot(
    w: &mut W,
    relay: String,
    author: String,
    title: String,
    hash_name: String,
    at: u64,
) {
    let author_account = account(&author);
    let event = sign_manifest(
        &author_account,
        KIND_NAPPLET_SNAPSHOT,
        None,
        Some(hash_fixture(&hash_name)),
        &title,
        at,
    )
    .await;
    let url = RelayUrl::parse(&relay).unwrap();
    w.transport
        .as_ref()
        .unwrap()
        .relay(&url)
        .store([event.clone()]);
    w.snapshot_event = Some(event);
}

#[when(expr = "the host resolves that snapshot reference using additive relay hint {string}")]
fn resolve_snapshot_with_hint(w: &mut W, relay: String) {
    let snap = w.snapshot_event.as_ref().expect("store snapshot first");
    let hint = RelayUrl::parse(&relay).unwrap();
    let reference = NappletRef::snapshot(snap.id);
    let sub = w
        .fava
        .as_ref()
        .unwrap()
        .napplet(&reference)
        .on_relays([hint])
        .start();
    let live = sub.live();
    w.primary_watch = Some(ManifestWatch { _sub: sub, live });
}

#[then(expr = "the live query emits the snapshot manifest with hash {word}")]
async fn live_emits_snapshot(w: &mut W, hash_name: String) {
    let expected_hash = hash_fixture(&hash_name);
    let snap_id = w.snapshot_event.as_ref().unwrap().id;
    let live = w.primary_watch.as_ref().unwrap().live.clone();
    wait_until(
        || {
            live.snapshot()
                .iter()
                .any(|manifest| manifest.id == snap_id && manifest.artifact_hash == expected_hash)
        },
        "snapshot manifest resolves via hint relay",
    )
    .await;
    let reqs = w.transport.as_ref().unwrap().reqs();
    assert_eq!(reqs.len(), 1);
    w.snapshot_sub_id = Some(reqs[0].1.clone());
}

#[when("the host drops the live handle and subscription")]
fn drop_primary_watch(w: &mut W) {
    w.primary_watch = None;
}

#[then(expr = "the relay request to {string} is closed")]
async fn relay_request_closed(w: &mut W, _relay: String) {
    let transport = w.transport.as_ref().unwrap().clone();
    let sub_id = w
        .snapshot_sub_id
        .clone()
        .expect("capture subscription id first");
    wait_until(
        || transport.closed(&sub_id),
        "dropping live handle and subscription closes the relay request",
    )
    .await;
}

#[when(expr = "the host resolves the kind 15129 root reference for {word}")]
async fn resolve_root(w: &mut W, author: String) {
    let author_key = pubkey(&author);
    let reference = NappletRef::root(author_key);
    let sub = w.fava.as_ref().unwrap().napplet(&reference).start();
    let live = sub.live();
    w.primary_watch = Some(ManifestWatch { _sub: sub, live });
    let transport = w.transport.as_ref().unwrap().clone();
    wait_until(
        || !transport.reqs().is_empty(),
        "REQ opened for root manifest",
    )
    .await;
}

#[when(
    expr = "relay {string} pushes a kind 15129 root manifest by {word} titled {string} with hash {word} at time {int}"
)]
#[when(
    expr = "relay {string} pushes an older kind 15129 root manifest by {word} titled {string} with hash {word} at time {int}"
)]
#[when(
    expr = "relay {string} pushes a newer kind 15129 root manifest by {word} titled {string} with hash {word} at time {int}"
)]
async fn relay_pushes_root(
    w: &mut W,
    relay: String,
    author: String,
    title: String,
    hash_name: String,
    at: u64,
) {
    let author_account = account(&author);
    let event = sign_manifest(
        &author_account,
        KIND_NAPPLET_ROOT,
        None,
        Some(hash_fixture(&hash_name)),
        &title,
        at,
    )
    .await;
    let url = RelayUrl::parse(&relay).unwrap();
    w.transport.as_ref().unwrap().relay(&url).push(event).await;
}

#[then(expr = "the live query emits 1 manifest with hash {word}")]
async fn live_emits_one_hash(w: &mut W, hash_name: String) {
    let expected = hash_fixture(&hash_name);
    let live = w.primary_watch.as_ref().unwrap().live.clone();
    wait_until(
        || {
            let snap = live.snapshot();
            snap.len() == 1 && snap.iter().next().unwrap().artifact_hash == expected
        },
        "expected live query to emit 1 manifest with matching hash",
    )
    .await;
}

#[then(expr = "the live query still emits 1 manifest with hash {word}")]
async fn live_still_emits_one_hash(w: &mut W, hash_name: String) {
    let expected = hash_fixture(&hash_name);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let snap = w.primary_watch.as_ref().unwrap().live.snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap.iter().next().unwrap().artifact_hash, expected);
}

#[when(expr = "the host resolves the kind 35129 named references {string} and {string} for {word}")]
async fn resolve_two_named(w: &mut W, first: String, second: String, author: String) {
    let author_key = pubkey(&author);
    let fava = w.fava.as_ref().unwrap();
    for identifier in [first, second] {
        let reference = NappletRef::named(author_key, &identifier).unwrap();
        let sub = fava.napplet(&reference).start();
        let live = sub.live();
        w.named_watches
            .insert(identifier, ManifestWatch { _sub: sub, live });
    }
    let transport = w.transport.as_ref().unwrap().clone();
    wait_until(|| !transport.reqs().is_empty(), "named REQs opened").await;
}

#[when(
    expr = "relay {string} pushes kind 35129 manifest {string} by {word} titled {string} with hash {word} at time {int}"
)]
async fn relay_pushes_named(
    w: &mut W,
    relay: String,
    identifier: String,
    author: String,
    title: String,
    hash_name: String,
    at: u64,
) {
    let author_account = account(&author);
    let event = sign_manifest(
        &author_account,
        KIND_NAPPLET_NAMED,
        Some(&identifier),
        Some(hash_fixture(&hash_name)),
        &title,
        at,
    )
    .await;
    w.named_events.insert(identifier, event.clone());
    let url = RelayUrl::parse(&relay).unwrap();
    w.transport.as_ref().unwrap().relay(&url).push(event).await;
}

#[when(
    expr = "relay {string} pushes a malformed kind 35129 manifest {string} by {word} without an artifact hash at time {int}"
)]
async fn relay_pushes_malformed_named(
    w: &mut W,
    relay: String,
    identifier: String,
    author: String,
    at: u64,
) {
    let author_account = account(&author);
    let event = sign_manifest(
        &author_account,
        KIND_NAPPLET_NAMED,
        Some(&identifier),
        None,
        "Broken",
        at,
    )
    .await;
    let url = RelayUrl::parse(&relay).unwrap();
    w.transport.as_ref().unwrap().relay(&url).push(event).await;
}

#[when(expr = "relay {string} pushes a NIP-09 deletion by {word} for {string} at time {int}")]
async fn relay_pushes_deletion(
    w: &mut W,
    relay: String,
    author: String,
    identifier: String,
    at: u64,
) {
    let author_account = account(&author);
    let fava = w.fava.as_ref().unwrap();
    let deletions = fava
        .subscribe(
            fava::Filter::new()
                .kinds(KIND_EVENT_DELETION)
                .authors(author_account.public_key()),
        )
        .start();
    w.deletion_sub = Some(deletions);

    let transport = w.transport.as_ref().unwrap().clone();
    wait_until(
        || {
            transport.reqs().iter().any(|(_, _, filters)| {
                filters
                    .iter()
                    .any(|filter| filter.kinds == Some(BTreeSet::from([KIND_EVENT_DELETION])))
            })
        },
        "kind-5 deletion REQ opened",
    )
    .await;

    let target = w
        .named_events
        .get(&identifier)
        .expect("named manifest pushed first")
        .clone();
    let coord =
        Coordinate::new(KIND_NAPPLET_NAMED, author_account.public_key()).identifier(&identifier);
    let deletion = author_account
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_EVENT_DELETION)
                .created_at(Timestamp::from_secs(at))
                .tag(Tag::event(target.id))
                .tag(Tag::coordinate(&coord, None)),
        )
        .await
        .unwrap();
    let url = RelayUrl::parse(&relay).unwrap();
    transport.relay(&url).push(deletion).await;
}

#[then(expr = "the {string} live query emits title {string} and hash {word}")]
async fn named_live_emits_title_and_hash(
    w: &mut W,
    identifier: String,
    title: String,
    hash_name: String,
) {
    let expected_hash = hash_fixture(&hash_name);
    let live = w.named_watches.get(&identifier).unwrap().live.clone();
    wait_until(
        || {
            let snap = live.snapshot();
            snap.len() == 1
                && snap.iter().next().unwrap().title.as_deref() == Some(title.as_str())
                && snap.iter().next().unwrap().artifact_hash == expected_hash
        },
        "named live query emits expected title and hash",
    )
    .await;
}

#[then(expr = "the {string} live query still emits hash {word}")]
fn named_live_still_emits_hash(w: &mut W, identifier: String, hash_name: String) {
    let expected_hash = hash_fixture(&hash_name);
    let snap = w.named_watches.get(&identifier).unwrap().live.snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap.iter().next().unwrap().artifact_hash, expected_hash);
}

#[then(expr = "the {string} live query retracts to empty")]
async fn named_live_retracts(w: &mut W, identifier: String) {
    let live = w.named_watches.get(&identifier).unwrap().live.clone();
    wait_until(
        || live.snapshot().is_empty(),
        "named live query retracts to empty",
    )
    .await;
}

#[given(
    expr = "{word} publishes kind 35129 manifest {string} titled {string} with hash {word} locally"
)]
fn publish_locally(
    w: &mut W,
    author: String,
    identifier: String,
    title: String,
    hash_name: String,
) {
    let author_account = account(&author);
    let fava = w.fava.as_ref().unwrap();
    fava.log_in(author_account.signer());
    let draft = EventBuilder::new()
        .kind(KIND_NAPPLET_NAMED)
        .set_content(format!("Local {title}"))
        .tag(Tag::identifier(&identifier))
        .tag(Tag::custom("x", [hash_fixture(&hash_name)]))
        .tag(Tag::custom("title", [title.as_str()]));
    fava.publish(draft)
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
}

#[when(
    expr = "the host resolves kind 35129 named reference {string} for {word} with relays disabled"
)]
fn resolve_offline(w: &mut W, identifier: String, author: String) {
    let author_key = pubkey(&author);
    let reference = NappletRef::named(author_key, &identifier).unwrap();
    let sub = w
        .fava
        .as_ref()
        .unwrap()
        .napplet(&reference)
        .use_relays(false)
        .start();
    let live = sub.live();
    w.offline_ref = Some(reference);
    w.primary_watch = Some(ManifestWatch { _sub: sub, live });
}

#[then(expr = "a one-shot cache query for that reference returns title {string} and hash {word}")]
fn one_shot_cache_query(w: &mut W, title: String, hash_name: String) {
    let reference = w.offline_ref.as_ref().unwrap();
    let events = w
        .fava
        .as_ref()
        .unwrap()
        .query(reference.filter())
        .get()
        .unwrap();
    assert_eq!(events.len(), 1);
    let decoded = NappletManifest::from_event(&events[0]).unwrap();
    assert_eq!(decoded.title.as_deref(), Some(title.as_str()));
    assert_eq!(decoded.artifact_hash, hash_fixture(&hash_name));
}

#[then("zero relay requests were opened")]
fn zero_relay_reqs(w: &mut W) {
    assert!(w.transport.as_ref().unwrap().reqs().is_empty());
}

#[given(expr = "relay {string} stores a mixed catalog for alice and bob")]
async fn relay_stores_mixed_catalog(w: &mut W, relay: String) {
    let alice = account("alice");
    let bob = account("bob");

    let snap = sign_manifest(
        &alice,
        KIND_NAPPLET_SNAPSHOT,
        None,
        Some(HASH_V1),
        "snap",
        10,
    )
    .await;
    let root = sign_manifest(&alice, KIND_NAPPLET_ROOT, None, Some(HASH_V2), "root", 20).await;
    let named = sign_manifest(
        &alice,
        KIND_NAPPLET_NAMED,
        Some("app"),
        Some(HASH_V3),
        "named",
        30,
    )
    .await;
    let invalid = sign_manifest(
        &alice,
        KIND_NAPPLET_SNAPSHOT,
        Some("bad-d"),
        Some(HASH_V1),
        "bad",
        40,
    )
    .await;
    let text_note = alice
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .created_at(Timestamp::from_secs(50))
                .set_content("not a napplet"),
        )
        .await
        .unwrap();
    let bobs_app = sign_manifest(
        &bob,
        KIND_NAPPLET_NAMED,
        Some("bob-app"),
        Some(HASH_V1),
        "bob",
        60,
    )
    .await;

    let url = RelayUrl::parse(&relay).unwrap();
    w.transport
        .as_ref()
        .unwrap()
        .relay(&url)
        .store([snap, root, named, invalid, text_note, bobs_app]);
}

#[when("the host subscribes to living manifests for an empty reactive author set")]
fn subscribe_empty_reactive_authors(w: &mut W) {
    let authors = Value::new(BTreeSet::<PublicKey>::new());
    let sub = w
        .fava
        .as_ref()
        .unwrap()
        .napplets_by(authors.live())
        .sorted(By::Newest)
        .start();
    let live = sub.live();
    w.reactive_authors = Some(authors);
    w.discovery_watch = Some(SortedWatch { _sub: sub, live });
}

#[then("zero relay requests were opened and the discovery set is empty")]
async fn zero_reqs_and_empty_discovery(w: &mut W) {
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(w.transport.as_ref().unwrap().reqs().is_empty());
    assert!(
        w.discovery_watch
            .as_ref()
            .unwrap()
            .live
            .snapshot()
            .is_empty()
    );
}

#[when(expr = "the reactive author set is updated to {word}")]
fn update_reactive_authors(w: &mut W, author: String) {
    let author_key = pubkey(&author);
    w.reactive_authors
        .as_ref()
        .unwrap()
        .set(BTreeSet::from([author_key]))
        .unwrap();
}

#[then(
    expr = "the living discovery set emits {word}'s valid 35129 and 15129 manifests newest first"
)]
async fn living_discovery_emits(w: &mut W, _author: String) {
    let live = w.discovery_watch.as_ref().unwrap().live.clone();
    wait_until(
        || live.snapshot().len() == 2,
        "living manifests (35129 and 15129) arrive",
    )
    .await;
    let titles: Vec<Option<String>> = live
        .snapshot()
        .iter()
        .map(|(manifest, _)| manifest.title.clone())
        .collect();
    assert_eq!(
        titles,
        vec![Some("named".to_owned()), Some("root".to_owned())]
    );
}

#[then(
    expr = "querying all manifest kinds for {word} returns all 3 valid manifest kinds while skipping invalid and unrelated events"
)]
async fn query_all_manifest_kinds(w: &mut W, author: String) {
    let author_key = pubkey(&author);
    let sub = w
        .fava
        .as_ref()
        .unwrap()
        .napplets(manifest_filter().authors(author_key))
        .sorted(By::Newest)
        .start();
    let live = sub.live();
    wait_until(
        || live.snapshot().len() == 3,
        "all 3 valid manifest kinds arrive via manifest_filter",
    )
    .await;
    let titles: Vec<Option<String>> = live
        .snapshot()
        .iter()
        .map(|(manifest, _)| manifest.title.clone())
        .collect();
    assert_eq!(
        titles,
        vec![
            Some("named".to_owned()),
            Some("root".to_owned()),
            Some("snap".to_owned()),
        ]
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
