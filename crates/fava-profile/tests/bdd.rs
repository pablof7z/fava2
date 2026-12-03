use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava::{Fava, PreparedRouter, Signer};
use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_live::Live;
use fava_primitives::{Event, FilterSnapshot, KIND_METADATA, PublicKey, RelayUrl, Tag, Timestamp};
use fava_profile::{FavaProfile, Profile};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay_pools::FavaRelayPools;
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;
use serde_json::Value;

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

impl Router for FixedRelay {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let filters = request
            .as_read()
            .map(|read| read.filters().to_vec())
            .unwrap_or_default();
        Box::new(FixedRelayWork(self.0.clone(), filters))
    }
}

struct FixedRelayWork(RelayUrl, Vec<FilterSnapshot>);

impl RouterWork for FixedRelayWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: vec![Destination {
                relay: self.0.clone(),
                filters: self.1.clone(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        }
    }
}

#[derive(Default, World)]
struct W {
    profile: Profile,
    existing: Option<Event>,
    finalized: Option<Event>,
    fava: Option<Fava>,
    transport: Option<MockTransport>,
    live_profile: Option<Live<Option<Profile>>>,
    subscription_id: Option<String>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W")
            .field("profile", &self.profile)
            .field("existing", &self.existing)
            .field("finalized", &self.finalized)
            .field("subscription_id", &self.subscription_id)
            .finish_non_exhaustive()
    }
}

fn account(name: &str) -> TestAccount {
    TestAccount::new(name)
}

fn key(name: &str) -> PublicKey {
    account(name).public_key()
}

fn parse_tag(cell: &str) -> Tag {
    let values: Vec<String> = serde_json::from_str(cell).expect("a tag is a JSON string array");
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
    w.finalized.as_ref().expect("finalize the profile first")
}

fn build_fava(relay: &RelayUrl) -> (Fava, MockTransport) {
    let transport = MockTransport::new();
    let routed_relay = relay.clone();
    let fava = Fava::builder(
        NoStore,
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(1000).unwrap(),
        ))),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers([PreparedRouter::new(move |_| {
        FixedRelay(routed_relay.clone())
    })])
    .build()
    .expect("build Fava instance");
    (fava, transport)
}

async fn wait_for_profile_name(live: &Live<Option<Profile>>, expected: &str) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let name = live.snapshot().as_ref().as_ref().and_then(Profile::name);
            if name.as_deref() == Some(expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("live profile reaches expected name");
}

#[given("a new empty profile")]
fn new_empty_profile(w: &mut W) {
    w.profile = Profile::new();
}

#[given(expr = "an existing kind 0 event by {word} with raw content {string} and no tags")]
fn existing_event_no_tags(w: &mut W, author: String, content: String) {
    let event = EventBuilder::new()
        .kind(KIND_METADATA)
        .set_content(content)
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(expr = "an existing kind 0 event by {word} with empty content and tags")]
fn existing_event_empty_content_tags(w: &mut W, author: String, step: &Step) {
    let event = EventBuilder::new()
        .kind(KIND_METADATA)
        .add_tags(table_tags(step))
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(expr = "an existing kind 0 event by {word} with raw content {string} and tags")]
fn existing_event_with_content_and_tags(w: &mut W, author: String, content: String, step: &Step) {
    let event = EventBuilder::new()
        .kind(KIND_METADATA)
        .set_content(content)
        .add_tags(table_tags(step))
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(
    expr = "an existing kind 0 event by {word} at creation time {int} with raw content {string} and tags"
)]
fn existing_event_at_time(w: &mut W, author: String, seconds: u64, content: String, step: &Step) {
    let event = EventBuilder::new()
        .kind(KIND_METADATA)
        .set_content(content)
        .add_tags(table_tags(step))
        .created_at(Timestamp::from_secs(seconds))
        .finalize(key(&author))
        .unwrap();
    w.existing = Some(event);
}

#[given(expr = "a Fava instance routed to {string} with no logged-in account")]
fn fava_without_login(w: &mut W, relay: String) {
    let relay = RelayUrl::parse(&relay).expect("valid relay URL");
    let (fava, transport) = build_fava(&relay);
    w.fava = Some(fava);
    w.transport = Some(transport);
}

#[given(expr = "a Fava instance routed to {string} with {word} logged in")]
fn fava_with_login(w: &mut W, relay: String, user: String) {
    let relay = RelayUrl::parse(&relay).expect("valid relay URL");
    let (fava, transport) = build_fava(&relay);
    fava.log_in(account(&user).signer());
    w.fava = Some(fava);
    w.transport = Some(transport);
}

#[when("a profile is read from that event")]
fn profile_from_existing(w: &mut W) {
    let event = w.existing.as_ref().expect("define an existing event first");
    w.profile = Profile::from(event);
}

#[when("the profile sets the named fields")]
fn set_named_fields(w: &mut W, step: &Step) {
    let table = step.table.as_ref().expect("the step needs a table");
    for row in &table.rows {
        let [field, value] = row.as_slice() else {
            panic!("each row must have [field, value]");
        };
        let profile = std::mem::take(&mut w.profile);
        w.profile = match field.as_str() {
            "name" => profile.set_name(value),
            "display_name" => profile.set_display_name(value),
            "about" => profile.set_about(value),
            "picture" => profile.set_picture(value),
            "banner" => profile.set_banner(value),
            "website" => profile.set_website(value),
            "lud16" => profile.set_lud16(value),
            "nip05" => profile.set_nip05(value),
            other => panic!("unknown named profile field: {other}"),
        };
    }
}

#[when(expr = "the profile sets {word} to {string}")]
fn set_single_named_field(w: &mut W, field: String, value: String) {
    let profile = std::mem::take(&mut w.profile);
    w.profile = match field.as_str() {
        "name" => profile.set_name(value),
        "display_name" => profile.set_display_name(value),
        "about" => profile.set_about(value),
        "picture" => profile.set_picture(value),
        "banner" => profile.set_banner(value),
        "website" => profile.set_website(value),
        "lud16" => profile.set_lud16(value),
        "nip05" => profile.set_nip05(value),
        other => panic!("unknown named profile field: {other}"),
    };
}

#[when(expr = "the profile sets generic field {string} to JSON {string}")]
fn set_generic_field(w: &mut W, key_name: String, raw_json: String) {
    let value: Value = serde_json::from_str(&raw_json).expect("valid JSON value");
    w.profile = std::mem::take(&mut w.profile).set(key_name, value);
}

#[when(expr = "the profile creation time is set to {int}")]
fn set_created_at(w: &mut W, seconds: u64) {
    w.profile = std::mem::take(&mut w.profile).created_at(Timestamp::from_secs(seconds));
}

#[when(expr = "the profile is finalized for {word}")]
fn finalize_profile(w: &mut W, author: String) {
    let event = EventBuilder::from(w.profile.clone())
        .finalize(key(&author))
        .expect("finalizing a profile succeeds");
    w.finalized = Some(event);
}

#[when(expr = "the app asks for {word}'s live profile")]
fn ask_live_profile(w: &mut W, user: String) {
    let fava = w.fava.as_ref().expect("Fava instance not initialized");
    w.live_profile = Some(fava.profile(key(&user)).start().live());
}

#[when(
    expr = "{string} pushes a signed kind 0 profile for {word} with name {string} at creation time {int}"
)]
async fn relay_pushes_profile(w: &mut W, relay: String, user: String, name: String, at: u64) {
    let relay = RelayUrl::parse(&relay).expect("valid relay URL");
    let event = account(&user)
        .signer()
        .sign(
            Profile::new()
                .set_name(name)
                .created_at(Timestamp::from_secs(at)),
        )
        .await
        .expect("sign profile event");
    w.transport
        .as_ref()
        .expect("transport not initialized")
        .relay(&relay)
        .push(event)
        .await;
}

#[when("the live profile handle is dropped")]
fn drop_live_profile(w: &mut W) {
    w.live_profile = None;
}

#[when(
    expr = "{word} publishes a new profile with name {string} and about {string} via fava.publish"
)]
fn publish_profile_via_fava(w: &mut W, _user: String, name: String, about: String) {
    let fava = w.fava.as_ref().expect("Fava instance not initialized");
    let draft = Profile::new().set_name(name).set_about(about);
    fava.publish(draft)
        .start()
        .expect("publishing profile starts cleanly");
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

#[then("the finalized event's JSON content equals")]
fn finalized_json_content_equals(w: &mut W, step: &Step) {
    let expected: Value = serde_json::from_str(
        step.docstring
            .as_ref()
            .expect("the step needs a JSON docstring"),
    )
    .expect("valid expected JSON");
    let actual: Value = serde_json::from_str(&finalized_event(w).content)
        .expect("finalized profile content is valid JSON");
    assert_eq!(actual, expected);
}

#[then("the finalized event's tags contain")]
fn finalized_tags_contain(w: &mut W, step: &Step) {
    let actual: Vec<Vec<String>> = finalized_event(w)
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect();
    for expected in table_rows(step) {
        assert!(
            actual.contains(&expected),
            "expected tag {expected:?} in {actual:?}"
        );
    }
}

#[then(expr = "reading {word} from the profile returns {string}")]
fn read_named_field_equals(w: &mut W, field: String, expected: String) {
    let actual = match field.as_str() {
        "name" => w.profile.name(),
        "display_name" => w.profile.display_name(),
        "about" => w.profile.about(),
        "picture" => w.profile.picture(),
        "banner" => w.profile.banner(),
        "website" => w.profile.website(),
        "lud16" => w.profile.lud16(),
        "nip05" => w.profile.nip05(),
        other => panic!("unknown named profile field: {other}"),
    };
    assert_eq!(actual.as_deref(), Some(expected.as_str()));
}

#[then(expr = "reading {word} from the profile returns nothing")]
fn read_named_field_none(w: &mut W, field: String) {
    let actual = match field.as_str() {
        "name" => w.profile.name(),
        "display_name" => w.profile.display_name(),
        "about" => w.profile.about(),
        "picture" => w.profile.picture(),
        "banner" => w.profile.banner(),
        "website" => w.profile.website(),
        "lud16" => w.profile.lud16(),
        "nip05" => w.profile.nip05(),
        other => panic!("unknown named profile field: {other}"),
    };
    assert_eq!(actual, None);
}

#[then(expr = "reading generic field {string} from the profile returns JSON {string}")]
fn read_generic_field_json(w: &mut W, key_name: String, raw_json: String) {
    let expected: Value = serde_json::from_str(&raw_json).expect("valid expected JSON");
    assert_eq!(w.profile.get(&key_name), Some(expected));
}

#[then(expr = "reading generic field {string} from the profile returns nothing")]
fn read_generic_field_none(w: &mut W, key_name: String) {
    assert_eq!(w.profile.get(&key_name), None);
}

#[then(expr = "name_to_show returns {string}")]
fn name_to_show_equals(w: &mut W, expected: String) {
    assert_eq!(w.profile.name_to_show().as_deref(), Some(expected.as_str()));
}

#[then("name_to_show returns nothing")]
fn name_to_show_none(w: &mut W) {
    assert_eq!(w.profile.name_to_show(), None);
}

#[then("the live profile is currently empty")]
fn live_profile_is_empty(w: &mut W) {
    let live = w.live_profile.as_ref().expect("ask for live profile first");
    assert!(live.snapshot().is_none());
}

#[then(expr = "Fava sends a kind 0 subscription request for {word} to {string}")]
async fn fava_sends_kind_0_req(w: &mut W, user: String, relay: String) {
    let expected_relay = RelayUrl::parse(&relay).expect("valid relay URL");
    let transport = w.transport.as_ref().expect("transport not initialized");
    tokio::time::timeout(Duration::from_secs(3), async {
        while transport.reqs().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("Fava sends a kind 0 REQ");
    let (relay_url, subscription_id, filters) = transport.reqs().remove(0);
    assert_eq!(relay_url, expected_relay);
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].kinds, Some(BTreeSet::from([KIND_METADATA])));
    assert_eq!(filters[0].authors, Some(BTreeSet::from([key(&user)])));
    w.subscription_id = Some(subscription_id);
}

#[then(expr = "the live profile shows name {string}")]
async fn live_profile_shows_name(w: &mut W, expected: String) {
    let live = w.live_profile.as_ref().expect("ask for live profile first");
    wait_for_profile_name(live, &expected).await;
}

#[then(expr = "Fava closes the kind 0 subscription on {string}")]
async fn fava_closes_subscription(w: &mut W, _relay: String) {
    let transport = w.transport.as_ref().expect("transport not initialized");
    let subscription_id = w
        .subscription_id
        .as_ref()
        .expect("capture subscription id first");
    tokio::time::timeout(Duration::from_secs(3), async {
        while !transport.closed(subscription_id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("dropping live profile closes the subscription");
}

#[then(expr = "asking for {word}'s live profile shows name {string} and about {string}")]
async fn asking_live_profile_shows_name_and_about(
    w: &mut W,
    user: String,
    expected_name: String,
    expected_about: String,
) {
    let fava = w.fava.as_ref().expect("Fava instance not initialized");
    let live = fava.profile(key(&user)).start().live();
    wait_for_profile_name(&live, &expected_name).await;
    let about = live.snapshot().as_ref().as_ref().and_then(Profile::about);
    assert_eq!(about.as_deref(), Some(expected_about.as_str()));
}

#[then(expr = "asking for {word}'s live profile is empty")]
fn asking_live_profile_is_empty(w: &mut W, user: String) {
    let fava = w.fava.as_ref().expect("Fava instance not initialized");
    let live = fava.profile(key(&user)).start().live();
    assert!(live.snapshot().is_none());
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
