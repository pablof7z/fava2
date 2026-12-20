use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava::{Fava, Filter, LatestSubscription, Subscription, ValueSubscription};
use fava_event_builder::{BuildError, EventBuilder, EventBuilderExt};
use fava_feed::Feed;
use fava_follows::{FavaFollows, FollowList};
use fava_live::Live;
use fava_primitives::{
    Coordinate, Decrypted, Event, EventId, ParseError, PublicKey, RelayUrl, SingleLetterTag, Tag,
    Timestamp,
};
use fava_publications_store_memory::MemoryPublicationStore;
use fava_relay::{ClientMessage, Connection, RelayMessage, ReqProgress, ReqState};
use fava_simple_groups::{
    KIND_SIMPLE_GROUP_ADMINS, KIND_SIMPLE_GROUP_LIST, KIND_SIMPLE_GROUP_MEMBERS,
    KIND_SIMPLE_GROUP_METADATA, List, SimpleGroup, SimpleGroupAdmin, SimpleGroupAdmins,
    SimpleGroupMembers, SimpleGroupMetadata, SimpleGroupPublish, SimpleGroupQueries,
    saved_simple_groups, simple_groups_admined_by, simple_groups_membered_by,
    simple_groups_saved_by,
};
use fava_test_support::TestAccount;
use fava_transport_mock::{MockSession, MockTransport};
use tokio::sync::mpsc;

type EnrichedGroupRow = (PublicKey, SimpleGroup, Option<SimpleGroupMetadata>);

#[derive(Default, World)]
struct W {
    // Management & construction state
    group: Option<SimpleGroup>,
    groups: BTreeMap<String, SimpleGroup>,
    draft: EventBuilder,
    constructed: Option<Result<SimpleGroup, ParseError>>,

    // Runtime & publication state
    transport: Option<MockTransport>,
    fava: Option<Fava>,
    published_event: Option<Arc<Event>>,
    published_targets: BTreeSet<RelayUrl>,
    published_routing_finished: bool,
    published_accepted: Option<Live<BTreeSet<RelayUrl>>>,
    content_sub: Option<Subscription>,

    // State decoding & reads
    metadata_event: Option<Event>,
    decoded_metadata: Option<SimpleGroupMetadata>,
    live_metadata_by_relay: BTreeMap<RelayUrl, Live<Option<SimpleGroupMetadata>>>,
    live_admins_by_relay: BTreeMap<RelayUrl, Live<Option<SimpleGroupAdmins>>>,
    live_members_by_relay: BTreeMap<RelayUrl, Live<Option<SimpleGroupMembers>>>,
    expected_event_ids: BTreeMap<(RelayUrl, u16), EventId>,

    // Ongoing stepped live state read (US3)
    stepped_members_sub: Option<LatestSubscription<SimpleGroupMembers>>,
    stepped_session: Option<MockSession>,
    stepped_sub_id: Option<String>,
    last_known_members_event_id: Option<EventId>,

    // Saved list state
    saved_list: List,
    existing_list_event: Option<Event>,
    existing_decrypted_list: Option<Decrypted>,
    finalized_list: Option<Result<Event, BuildError>>,

    // Reactive composition state
    composition_list: Option<ValueSubscription<EnrichedGroupRow>>,
    composition_feed: Option<Feed>,
}

impl std::fmt::Debug for W {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("W").finish_non_exhaustive()
    }
}

fn account(name: &str) -> TestAccount {
    TestAccount::new(name)
}

fn key(name: &str) -> PublicKey {
    account(name).public_key()
}

fn bob() -> PublicKey {
    key("bob")
}

fn event_id() -> EventId {
    EventId::from_byte_array([7; 32])
}

fn address() -> Coordinate {
    Coordinate::new(30023, bob()).identifier("article")
}

fn make_fava(transport: &MockTransport) -> Fava {
    Fava::builder(
        MemoryPublicationStore::new(),
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(NonZeroUsize::new(1000).unwrap()),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap()
}

fn parse_csv(csv: &str) -> Vec<&str> {
    if csv.trim().is_empty() {
        Vec::new()
    } else {
        csv.split(',').map(str::trim).collect()
    }
}

fn parse_tag(cell: &str) -> Tag {
    let resolved = cell
        .replace("{bob}", &bob().to_hex())
        .replace("{event}", &event_id().to_hex())
        .replace("{address}", &address().to_string());
    let values: Vec<String> = serde_json::from_str(&resolved).unwrap();
    Tag::parse(values).unwrap()
}

fn table_tags(step: &Step) -> Vec<Tag> {
    step.table
        .as_ref()
        .expect("step requires a tag table")
        .rows
        .iter()
        .map(|cells| parse_tag(&cells[0]))
        .collect()
}

fn table_rows(step: &Step) -> Vec<Vec<String>> {
    table_tags(step)
        .into_iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect()
}

fn finalize_with(draft: impl Into<EventBuilder>, author: PublicKey) -> Event {
    draft.into().finalize(author).unwrap()
}

async fn signed_state(
    signer: &TestAccount,
    kind: u16,
    id: &str,
    tags: impl IntoIterator<Item = Tag>,
    time: u64,
) -> Event {
    signer
        .sign(finalize_with(
            EventBuilder::new()
                .kind(kind)
                .pubkey(signer.public_key())
                .tag(Tag::custom("d", [id]))
                .add_tags(tags)
                .created_at(Timestamp::from_secs(time)),
            signer.public_key(),
        ))
        .await
}

async fn signed_follows(author: &TestAccount, people: &[PublicKey], time: u64) -> Event {
    let list = people
        .iter()
        .fold(FollowList::new(), |list, person| list.follow(*person));
    author
        .sign(finalize_with(
            list.pubkey(author.public_key())
                .created_at(Timestamp::from_secs(time)),
            author.public_key(),
        ))
        .await
}

async fn signed_bookmarks(author: &TestAccount, groups: &[&SimpleGroup], time: u64) -> Event {
    let list = groups
        .iter()
        .fold(List::new(), |list, group| list.add_group(group));
    author
        .sign(finalize_with(
            list.pubkey(author.public_key())
                .created_at(Timestamp::from_secs(time)),
            author.public_key(),
        ))
        .await
}

async fn signed_group_post(
    author: &TestAccount,
    group_id: &str,
    content: &str,
    time: u64,
) -> Event {
    author
        .sign(finalize_with(
            EventBuilder::new()
                .kind(1)
                .pubkey(author.public_key())
                .created_at(Timestamp::from_secs(time))
                .set_content(content)
                .tag(Tag::custom("h", [group_id])),
            author.public_key(),
        ))
        .await
}

async fn processed(fava: &Fava, relay: RelayUrl, id: EventId) {
    let (sent, mut received) = mpsc::unbounded_channel();
    let barrier = fava
        .subscribe(Filter::new().ids(id))
        .only_on_relays([relay])
        .groupable(false)
        .on_eose(move |_, _| sent.send(()).unwrap())
        .start();
    tokio::time::timeout(Duration::from_secs(5), received.recv())
        .await
        .unwrap()
        .unwrap();
    barrier.stop();
}

async fn until<T: Send + Sync + 'static>(mut live: Live<T>, matches: impl Fn(&T) -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if matches(&live.snapshot()) {
                break;
            }
            live.changed().await.expect("live value stays open");
        }
    })
    .await
    .expect("timed out waiting for expected live value");
}

// ---------------------------------------------------------------------------
// Management steps (management.feature)
// ---------------------------------------------------------------------------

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
    assert_eq!(event(w).tags.as_slice(), table_tags(step));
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

// ---------------------------------------------------------------------------
// Construction & publishing steps (publishing.feature)
// ---------------------------------------------------------------------------

#[when(expr = "I construct a simple group with empty id on {string}")]
fn construct_empty_id(w: &mut W, relay: String) {
    w.constructed = Some(SimpleGroup::new("", [relay]));
}

#[when(expr = "I construct a simple group {string} with no relays")]
fn construct_no_relays(w: &mut W, id: String) {
    w.constructed = Some(SimpleGroup::new(id, [] as [&str; 0]));
}

#[when(expr = "I construct a simple group {string} on relays {string}")]
fn construct_with_relays(w: &mut W, id: String, relays: String) {
    w.constructed = Some(SimpleGroup::new(id, parse_csv(&relays)));
}

#[then("simple group construction fails")]
fn construction_fails(w: &mut W) {
    assert!(w.constructed.as_ref().expect("construct first").is_err());
}

#[then(expr = "simple group construction succeeds with id {string} and relays {string}")]
fn construction_succeeds(w: &mut W, id: String, relays: String) {
    let group = w
        .constructed
        .as_ref()
        .expect("construct first")
        .as_ref()
        .expect("expected Ok");
    assert_eq!(group.id(), id);
    let actual: Vec<&str> = group.relays().iter().map(RelayUrl::as_str).collect();
    assert_eq!(actual, parse_csv(&relays));
}

#[given(expr = "a fava runtime logged in as {word}")]
fn fava_logged_in(w: &mut W, name: String) {
    let transport = MockTransport::new();
    let fava = make_fava(&transport);
    fava.log_in(account(&name).signer());
    w.transport = Some(transport);
    w.fava = Some(fava);
}

#[given(expr = "a simple group {word} on {string}")]
fn register_group(w: &mut W, id: String, relay: String) {
    let group = SimpleGroup::new(&id, [relay]).unwrap();
    w.groups.insert(id, group);
}

#[given(expr = "a stepped fava runtime logged in as {word} with group {word} on {string}")]
fn stepped_fava_with_group(w: &mut W, name: String, id: String, relay: String) {
    let transport = MockTransport::new();
    let group = SimpleGroup::new(&id, [relay]).unwrap();
    transport.relay(&group.relays()[0]).stepped(true);
    let fava = make_fava(&transport);
    fava.log_in(account(&name).signer());
    w.transport = Some(transport);
    w.fava = Some(fava);
    w.groups.insert(id, group);
}

#[when(expr = "I publish a kind {int} draft with content {string} to simple group {word}")]
fn publish_single_group(w: &mut W, kind: u16, content: String, id: String) {
    let fava = w.fava.as_ref().unwrap();
    let group = &w.groups[&id];
    let draft = EventBuilder::new().kind(kind).set_content(content);
    let pub_id = group.publish(fava, draft).start().unwrap();
    let live = fava.publication(pub_id).unwrap();
    let snap = live.snapshot();
    w.published_event = Some(snap.record.event.clone());
    w.published_targets = snap.record.targets.clone();
    w.published_routing_finished = snap.record.routing_finished;
    w.published_accepted = Some(live.map(|state| state.record.accepted_relays()));
}

#[when(
    expr = "I publish a kind {int} draft with content {string} already tagged for {word} into {word} and {word} with outside relay {string}"
)]
fn publish_multi_group(
    w: &mut W,
    kind: u16,
    content: String,
    existing_h: String,
    first: String,
    second: String,
    outside: String,
) {
    let fava = w.fava.as_ref().unwrap();
    let g1 = &w.groups[&first];
    let g2 = &w.groups[&second];
    let draft = EventBuilder::new()
        .kind(kind)
        .set_content(content)
        .tag(Tag::custom("h", [existing_h]));
    let outside_url = RelayUrl::parse(&outside).unwrap();
    let pub_id = [g1, g2]
        .publish(fava, draft)
        .on_relays([outside_url])
        .start()
        .unwrap();
    let live = fava.publication(pub_id).unwrap();
    let snap = live.snapshot();
    w.published_event = Some(snap.record.event.clone());
    w.published_targets = snap.record.targets.clone();
    w.published_routing_finished = snap.record.routing_finished;
    w.published_accepted = Some(live.map(|state| state.record.accepted_relays()));
}

#[when(
    expr = "I publish a join request with code {string} to simple group {word} using {word}'s session"
)]
fn publish_join_with_session(w: &mut W, code: String, id: String, signer_name: String) {
    let fava = w.fava.as_ref().unwrap();
    let group = &w.groups[&id];
    let other = account(&signer_name);
    let pub_id = group
        .publish(fava, group.join_request(Some(&code)))
        .with_session(other.signer())
        .start()
        .unwrap();
    let live = fava.publication(pub_id).unwrap();
    let snap = live.snapshot();
    w.published_event = Some(snap.record.event.clone());
    w.published_targets = snap.record.targets.clone();
    w.published_routing_finished = snap.record.routing_finished;
    w.published_accepted = Some(live.map(|state| state.record.accepted_relays()));
}

#[then(expr = "the published event has kind {int} and content {string}")]
fn published_kind_and_content(w: &mut W, kind: u16, content: String) {
    let ev = w.published_event.as_ref().unwrap();
    assert_eq!(ev.kind, kind);
    assert_eq!(ev.content, content);
}

#[then(expr = "the published event is authored by {word}")]
fn published_author(w: &mut W, name: String) {
    let ev = w.published_event.as_ref().unwrap();
    assert_eq!(ev.pubkey, key(&name));
}

#[then("the published event's tags are")]
fn published_tags(w: &mut W, step: &Step) {
    let ev = w.published_event.as_ref().unwrap();
    assert_eq!(ev.tags.as_slice(), table_tags(step));
}

#[then(expr = "the publication targets only relays {string}")]
fn published_targets(w: &mut W, relays: String) {
    let expected: BTreeSet<RelayUrl> = parse_csv(&relays)
        .into_iter()
        .map(|url| RelayUrl::parse(url).unwrap())
        .collect();
    assert_eq!(w.published_targets, expected);
    assert!(w.published_routing_finished);
}

#[then(expr = "relay {string} receives no connections")]
fn relay_no_connections(w: &mut W, relay: String) {
    let url = RelayUrl::parse(&relay).unwrap();
    assert_eq!(w.transport.as_ref().unwrap().relay(&url).connects(), 0);
}

#[then(expr = "relay {string} receives and accepts a kind {int} event signed by {word} with rows")]
async fn relay_receives_and_accepts(
    w: &mut W,
    relay_str: String,
    kind: u16,
    signer_name: String,
    step: &Step,
) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let relay = w.transport.as_ref().unwrap().relay(&url);
    let mut accepted = w.published_accepted.as_ref().unwrap().clone();
    let expected_tags = table_tags(step);

    tokio::time::timeout(Duration::from_secs(5), async {
        relay.next_connect().await.accept();
        let ClientMessage::Event(ev) = relay.next_write().await.finish() else {
            panic!("expected EVENT frame on wire");
        };
        assert_eq!(ev.kind, kind);
        assert_eq!(ev.pubkey, key(&signer_name));
        assert_eq!(ev.tags.as_slice(), expected_tags);
        ev.verify().unwrap();
        relay
            .reply(RelayMessage::Ok {
                event_id: ev.id,
                accepted: true,
                message: "accepted".into(),
            })
            .await;
        while !accepted.snapshot().contains(&url) {
            accepted.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
}

// ---------------------------------------------------------------------------
// State decoding, live metadata, rosters & content (state_and_content.feature)
// ---------------------------------------------------------------------------

#[given(expr = "a kind 39000 metadata event for {word} with rows")]
fn metadata_event_with_rows(w: &mut W, _id: String, step: &Step) {
    let ev = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_METADATA)
        .add_tags(table_tags(step))
        .finalize(key("relay_one"))
        .unwrap();
    w.metadata_event = Some(ev);
}

#[when("I decode that metadata event")]
fn decode_metadata_event(w: &mut W) {
    w.decoded_metadata = SimpleGroupMetadata::from_event(w.metadata_event.as_ref().unwrap());
}

#[then(expr = "the decoded metadata keeps the event identity and signer {word}")]
fn assert_decoded_identity(w: &mut W, signer_name: String) {
    let ev = w.metadata_event.as_ref().expect("metadata event");
    let m = w.decoded_metadata.as_ref().expect("decoded metadata");
    assert_eq!(m.event_id, ev.id);
    assert_eq!(m.relay_pubkey, key(&signer_name));
}

#[then(expr = "the decoded metadata has id {string}, name {string}, and about {string}")]
fn assert_decoded_text(w: &mut W, id: String, name: String, about: String) {
    let m = w.decoded_metadata.as_ref().expect("decoded metadata");
    assert_eq!(m.id, id);
    assert_eq!(m.name.as_deref(), Some(name.as_str()));
    assert_eq!(m.about.as_deref(), Some(about.as_str()));
}

#[then(expr = "the decoded metadata has private {word}, closed {word}, and restricted {word}")]
fn assert_decoded_flags(w: &mut W, private: String, closed: String, restricted: String) {
    let m = w.decoded_metadata.as_ref().expect("decoded metadata");
    assert_eq!(m.private, private.parse::<bool>().unwrap());
    assert_eq!(m.closed, closed.parse::<bool>().unwrap());
    assert_eq!(m.restricted, restricted.parse::<bool>().unwrap());
}

#[then(expr = "the decoded metadata has supported kinds {string} and children {string}")]
fn assert_decoded_kinds_and_children(w: &mut W, kinds: String, children: String) {
    let m = w.decoded_metadata.as_ref().expect("decoded metadata");
    let expected_kinds: Vec<u16> = parse_csv(&kinds)
        .into_iter()
        .map(|k| k.parse().unwrap())
        .collect();
    let expected_children: Vec<String> = parse_csv(&children)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(m.supported_kinds, Some(expected_kinds));
    assert_eq!(m.children, expected_children);
}

#[then(expr = "the decoded metadata retains {int} original rows")]
fn assert_decoded_row_count(w: &mut W, count: usize) {
    let m = w.decoded_metadata.as_ref().expect("decoded metadata");
    assert_eq!(m.tags.len(), count);
}

#[given(expr = "a fava runtime with multi-relay group {word} on {string}")]
fn fava_multi_relay_group(w: &mut W, id: String, relays: String) {
    let transport = MockTransport::new();
    let group = SimpleGroup::new(&id, parse_csv(&relays)).unwrap();
    let fava = make_fava(&transport);
    w.transport = Some(transport);
    w.fava = Some(fava);
    w.groups.insert(id, group);
}

#[given(expr = "relay {string} serves metadata {string} for {word} signed by {word} at time {int}")]
async fn relay_serves_metadata(
    w: &mut W,
    relay_str: String,
    name: String,
    id: String,
    signer_name: String,
    time: u64,
) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let ev = signed_state(
        &account(&signer_name),
        KIND_SIMPLE_GROUP_METADATA,
        &id,
        [Tag::custom("name", [name])],
        time,
    )
    .await;
    w.expected_event_ids
        .insert((url.clone(), KIND_SIMPLE_GROUP_METADATA), ev.id);
    w.transport.as_ref().unwrap().relay(&url).store([ev]);
}

#[when(expr = "I observe per-relay live metadata for simple group {word}")]
fn observe_per_relay_live_metadata(w: &mut W, id: String) {
    let fava = w.fava.as_ref().unwrap();
    let group = &w.groups[&id];
    w.live_metadata_by_relay.clear();
    for (relay, query) in group.metadata(fava) {
        w.live_metadata_by_relay.insert(relay, query.start().live());
    }
}

#[then(expr = "relay {string} live metadata becomes {string} signed by {word}")]
async fn wait_per_relay_live_metadata(
    w: &mut W,
    relay_str: String,
    name: String,
    signer_name: String,
) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let expected_id = w.expected_event_ids[&(url.clone(), KIND_SIMPLE_GROUP_METADATA)];
    let expected_signer = key(&signer_name);
    let live = w.live_metadata_by_relay[&url].clone();
    until(live, move |current| {
        current.as_ref().is_some_and(|m| {
            m.event_id == expected_id
                && m.relay_pubkey == expected_signer
                && m.name.as_deref() == Some(name.as_str())
        })
    })
    .await;
}

#[when(expr = "relay {string} pushes metadata {string} for {word} signed by {word} at time {int}")]
async fn relay_pushes_metadata(
    w: &mut W,
    relay_str: String,
    name: String,
    id: String,
    signer_name: String,
    time: u64,
) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let ev = signed_state(
        &account(&signer_name),
        KIND_SIMPLE_GROUP_METADATA,
        &id,
        [Tag::custom("name", [name])],
        time,
    )
    .await;
    let ev_id = ev.id;
    w.expected_event_ids
        .insert((url.clone(), KIND_SIMPLE_GROUP_METADATA), ev_id);
    w.transport.as_ref().unwrap().relay(&url).push(ev).await;
    processed(w.fava.as_ref().unwrap(), url, ev_id).await;
}

#[then(expr = "relay {string} live metadata stays {string}")]
fn per_relay_live_metadata_stays(w: &mut W, relay_str: String, name: String) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let current = w.live_metadata_by_relay[&url].snapshot();
    assert_eq!(
        current.as_ref().as_ref().and_then(|m| m.name.as_deref()),
        Some(name.as_str())
    );
}

#[given(
    expr = "relay {string} serves admin {word} with role {string} and member {word} for {word} signed by {word} with a malformed p row"
)]
async fn relay_serves_admins_and_members(
    w: &mut W,
    relay_str: String,
    admin_user: String,
    role: String,
    member_user: String,
    group_id: String,
    signer_name: String,
) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let signer = account(&signer_name);
    let admins_ev = signed_state(
        &signer,
        KIND_SIMPLE_GROUP_ADMINS,
        &group_id,
        [
            Tag::custom("p", [key(&admin_user).to_hex(), role]),
            Tag::parse(["p", "not-a-hex-key"]).unwrap(),
        ],
        1,
    )
    .await;
    let members_ev = signed_state(
        &signer,
        KIND_SIMPLE_GROUP_MEMBERS,
        &group_id,
        [
            Tag::public_key(key(&member_user)),
            Tag::parse(["p"]).unwrap(),
        ],
        1,
    )
    .await;
    w.expected_event_ids
        .insert((url.clone(), KIND_SIMPLE_GROUP_ADMINS), admins_ev.id);
    w.expected_event_ids
        .insert((url.clone(), KIND_SIMPLE_GROUP_MEMBERS), members_ev.id);
    w.transport
        .as_ref()
        .unwrap()
        .relay(&url)
        .store([admins_ev, members_ev]);
}

#[when(expr = "I read per-relay admins and members for simple group {word}")]
async fn read_per_relay_admins_and_members(w: &mut W, id: String) {
    let fava = w.fava.as_ref().unwrap();
    let group = &w.groups[&id];
    w.live_admins_by_relay.clear();
    w.live_members_by_relay.clear();

    for (relay, query) in group.admins(fava) {
        let live = query.start().live();
        until(live.clone(), |snap| snap.is_some()).await;
        w.live_admins_by_relay.insert(relay, live);
    }
    for (relay, query) in group.members(fava) {
        let live = query.start().live();
        until(live.clone(), |snap| snap.is_some()).await;
        w.live_members_by_relay.insert(relay, live);
    }
}

#[when(
    expr = "relay {string} pushes admin {word} with role {string} and member {word} for {word} signed by {word} at time {int}"
)]
#[allow(clippy::too_many_arguments)]
async fn relay_pushes_admins_and_members(
    w: &mut W,
    relay_str: String,
    admin_user: String,
    role: String,
    member_user: String,
    group_id: String,
    signer_name: String,
    time: u64,
) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let signer = account(&signer_name);
    let admins_ev = signed_state(
        &signer,
        KIND_SIMPLE_GROUP_ADMINS,
        &group_id,
        [Tag::custom("p", [key(&admin_user).to_hex(), role])],
        time,
    )
    .await;
    let members_ev = signed_state(
        &signer,
        KIND_SIMPLE_GROUP_MEMBERS,
        &group_id,
        [Tag::public_key(key(&member_user))],
        time,
    )
    .await;
    let admins_id = admins_ev.id;
    let members_id = members_ev.id;
    w.expected_event_ids
        .insert((url.clone(), KIND_SIMPLE_GROUP_ADMINS), admins_id);
    w.expected_event_ids
        .insert((url.clone(), KIND_SIMPLE_GROUP_MEMBERS), members_id);
    let relay = w.transport.as_ref().unwrap().relay(&url);
    relay.push(admins_ev).await;
    relay.push(members_ev).await;
    processed(w.fava.as_ref().unwrap(), url, members_id).await;
}

#[then(
    expr = "relay {string} reports admin {word} with role {string} and member {word} signed by {word}"
)]
async fn assert_relay_admins_and_members(
    w: &mut W,
    relay_str: String,
    admin_user: String,
    role: String,
    member_user: String,
    signer_name: String,
) {
    assert_relay_admins_and_members_snapshot(
        w,
        relay_str,
        admin_user,
        role,
        member_user,
        signer_name,
    )
    .await;
}

#[then(
    expr = "relay {string} reports only admin {word} with role {string} and only member {word} signed by {word}"
)]
async fn assert_relay_only_admins_and_members(
    w: &mut W,
    relay_str: String,
    admin_user: String,
    role: String,
    member_user: String,
    signer_name: String,
) {
    assert_relay_admins_and_members_snapshot(
        w,
        relay_str,
        admin_user,
        role,
        member_user,
        signer_name,
    )
    .await;
}

#[then(
    expr = "relay {string} still reports admin {word} with role {string} and member {word} signed by {word}"
)]
async fn assert_relay_still_admins_and_members(
    w: &mut W,
    relay_str: String,
    admin_user: String,
    role: String,
    member_user: String,
    signer_name: String,
) {
    assert_relay_admins_and_members_snapshot(
        w,
        relay_str,
        admin_user,
        role,
        member_user,
        signer_name,
    )
    .await;
}

async fn assert_relay_admins_and_members_snapshot(
    w: &W,
    relay_str: String,
    admin_user: String,
    role: String,
    member_user: String,
    signer_name: String,
) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let signer = key(&signer_name);
    let expected_admins = Some(SimpleGroupAdmins {
        event_id: w.expected_event_ids[&(url.clone(), KIND_SIMPLE_GROUP_ADMINS)],
        relay_pubkey: signer,
        admins: vec![SimpleGroupAdmin {
            pubkey: key(&admin_user),
            roles: vec![role],
        }],
    });
    let expected_members = Some(SimpleGroupMembers {
        event_id: w.expected_event_ids[&(url.clone(), KIND_SIMPLE_GROUP_MEMBERS)],
        relay_pubkey: signer,
        members: vec![key(&member_user)],
    });
    until(w.live_admins_by_relay[&url].clone(), move |snap| {
        *snap == expected_admins
    })
    .await;
    until(w.live_members_by_relay[&url].clone(), move |snap| {
        *snap == expected_members
    })
    .await;
}

// Ongoing live state monitoring BDD steps (US3)

#[when(expr = "I start an ongoing live members read for simple group {word} on {string}")]
async fn start_ongoing_stepped_members(w: &mut W, id: String, relay_str: String) {
    let fava = w.fava.as_ref().unwrap();
    let group = &w.groups[&id];
    let url = RelayUrl::parse(&relay_str).unwrap();
    let (_, query) = group
        .members(fava)
        .into_iter()
        .find(|(relay, _)| *relay == url)
        .expect("relay on group");
    let sub = query.groupable(false).start();
    let relay = w.transport.as_ref().unwrap().relay(&url);
    let (session, sub_id) = tokio::time::timeout(Duration::from_secs(5), async {
        let session = relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected ongoing members REQ");
        };
        (session, subscription_id)
    })
    .await
    .unwrap();
    w.stepped_members_sub = Some(sub);
    w.stepped_session = Some(session);
    w.stepped_sub_id = Some(sub_id);
}

#[then("the live members read is catching up before EOSE with no snapshot")]
async fn assert_catching_up_before_eose(w: &mut W) {
    let sub = w.stepped_members_sub.as_ref().unwrap();
    let req = sub.requests().snapshot()[0].clone();
    until(req.progress.clone(), |p| {
        *p == ReqProgress {
            state: ReqState::Active,
            eose: false,
        }
    })
    .await;
    assert!(sub.live().snapshot().is_none());
}

#[when(
    expr = "stepped relay {string} delivers member {word} signed by {word} at time {int} and EOSE"
)]
async fn stepped_delivers_member_and_eose(
    w: &mut W,
    _relay_str: String,
    member_name: String,
    signer_name: String,
    time: u64,
) {
    let session = w.stepped_session.as_ref().unwrap();
    let sub_id = w.stepped_sub_id.as_ref().unwrap().clone();
    let ev = signed_state(
        &account(&signer_name),
        KIND_SIMPLE_GROUP_MEMBERS,
        "pizza",
        [Tag::public_key(key(&member_name))],
        time,
    )
    .await;
    w.last_known_members_event_id = Some(ev.id);
    session
        .reply(RelayMessage::Event {
            subscription_id: sub_id.clone(),
            event: ev,
        })
        .await;
    session
        .reply(RelayMessage::Eose {
            subscription_id: sub_id,
        })
        .await;
}

#[then(expr = "the live members snapshot contains {word} signed by {word} and EOSE is complete")]
async fn assert_live_members_populated_eose(w: &mut W, member_name: String, signer_name: String) {
    let sub = w.stepped_members_sub.as_ref().unwrap();
    let expected = Some(SimpleGroupMembers {
        event_id: w.last_known_members_event_id.unwrap(),
        relay_pubkey: key(&signer_name),
        members: vec![key(&member_name)],
    });
    until(sub.live(), move |snap| *snap == expected).await;
    let req = sub.requests().snapshot()[0].clone();
    until(req.progress.clone(), |p| {
        *p == ReqProgress {
            state: ReqState::Active,
            eose: true,
        }
    })
    .await;
}

#[when(
    expr = "stepped relay {string} delivers an empty members event signed by {word} at time {int}"
)]
async fn stepped_delivers_empty_members(
    w: &mut W,
    _relay_str: String,
    signer_name: String,
    time: u64,
) {
    let session = w.stepped_session.as_ref().unwrap();
    let sub_id = w.stepped_sub_id.as_ref().unwrap().clone();
    let ev = signed_state(
        &account(&signer_name),
        KIND_SIMPLE_GROUP_MEMBERS,
        "pizza",
        [],
        time,
    )
    .await;
    w.last_known_members_event_id = Some(ev.id);
    session
        .reply(RelayMessage::Event {
            subscription_id: sub_id,
            event: ev,
        })
        .await;
}

#[then(expr = "the live members snapshot is present and empty signed by {word}")]
async fn assert_live_members_present_empty(w: &mut W, signer_name: String) {
    let sub = w.stepped_members_sub.as_ref().unwrap();
    let expected = Some(SimpleGroupMembers {
        event_id: w.last_known_members_event_id.unwrap(),
        relay_pubkey: key(&signer_name),
        members: vec![],
    });
    until(sub.live(), move |snap| *snap == expected).await;
}

#[when(expr = "stepped relay {string} sends CLOSED with reason {string}")]
async fn stepped_sends_closed(w: &mut W, _relay_str: String, reason: String) {
    let session = w.stepped_session.as_ref().unwrap();
    let sub_id = w.stepped_sub_id.as_ref().unwrap().clone();
    session
        .reply(RelayMessage::Closed {
            subscription_id: sub_id,
            message: reason,
        })
        .await;
}

#[then(
    expr = "the live members progress is closed with reason {string} while keeping the last-known snapshot"
)]
async fn assert_live_members_closed_last_known(w: &mut W, reason: String) {
    let sub = w.stepped_members_sub.as_ref().unwrap();
    let req = sub.requests().snapshot()[0].clone();
    let expected_progress = ReqProgress {
        state: ReqState::Closed(reason),
        eose: false,
    };
    until(req.progress.clone(), move |p| *p == expected_progress).await;
    assert_eq!(
        sub.live().snapshot().as_ref().as_ref().unwrap().event_id,
        w.last_known_members_event_id.unwrap()
    );
}

#[when(expr = "stepped relay {string} disconnects and reconnects without EOSE yet")]
async fn stepped_disconnects_and_reconnects(w: &mut W, relay_str: String) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let relay = w.transport.as_ref().unwrap().relay(&url);
    w.stepped_session.take().unwrap().disconnect();

    let sub = w.stepped_members_sub.as_ref().unwrap();
    let req = sub.requests().snapshot()[0].clone();
    until(req.progress.clone(), |p| {
        *p == ReqProgress {
            state: ReqState::Pending,
            eose: false,
        }
    })
    .await;

    let (session2, sub_id_2) = tokio::time::timeout(Duration::from_secs(5), async {
        let session = relay.next_connect().await.accept();
        let ClientMessage::Req {
            subscription_id, ..
        } = relay.next_write().await.finish()
        else {
            panic!("expected rewritten REQ after reconnect");
        };
        (session, subscription_id)
    })
    .await
    .unwrap();
    until(req.relay.connection(), |c| *c == Connection::Connected).await;
    w.stepped_session = Some(session2);
    w.stepped_sub_id = Some(sub_id_2);
}

#[then("the live members progress has EOSE incomplete while keeping the last-known snapshot")]
async fn assert_live_members_eose_incomplete_last_known(w: &mut W) {
    let sub = w.stepped_members_sub.as_ref().unwrap();
    let req = sub.requests().snapshot()[0].clone();
    until(req.progress.clone(), |p| {
        *p == ReqProgress {
            state: ReqState::Active,
            eose: false,
        }
    })
    .await;
    assert_eq!(
        sub.live().snapshot().as_ref().as_ref().unwrap().event_id,
        w.last_known_members_event_id.unwrap()
    );
}

#[when(expr = "stepped relay {string} sends EOSE on the reconnected session")]
async fn stepped_sends_eose_on_reconnected(w: &mut W, _relay_str: String) {
    let session = w.stepped_session.as_ref().unwrap();
    let sub_id = w.stepped_sub_id.as_ref().unwrap().clone();
    session
        .reply(RelayMessage::Eose {
            subscription_id: sub_id,
        })
        .await;
}

#[then("the live members progress has EOSE complete while keeping the last-known snapshot")]
async fn assert_live_members_eose_complete_last_known(w: &mut W) {
    let sub = w.stepped_members_sub.as_ref().unwrap();
    let req = sub.requests().snapshot()[0].clone();
    until(req.progress.clone(), |p| {
        *p == ReqProgress {
            state: ReqState::Active,
            eose: true,
        }
    })
    .await;
    assert_eq!(
        sub.live().snapshot().as_ref().as_ref().unwrap().event_id,
        w.last_known_members_event_id.unwrap()
    );
    if let Some(sub) = w.stepped_members_sub.take() {
        sub.stop();
    }
}

#[when(
    expr = "I subscribe to content of simple group {word} for kinds {string} with limit {int} and outside relay {string}"
)]
async fn subscribe_group_content(
    w: &mut W,
    id: String,
    kinds_csv: String,
    limit: usize,
    outside: String,
) {
    let fava = w.fava.as_ref().unwrap();
    let group = &w.groups[&id];
    let kinds: Vec<u16> = parse_csv(&kinds_csv)
        .into_iter()
        .map(|k| k.parse().unwrap())
        .collect();
    let outside_url = RelayUrl::parse(&outside).unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let sub = group
        .content_subscribe(fava, move |filter| filter.kinds(kinds).limit(limit))
        .on_relays([outside_url])
        .groupable(false)
        .on_eose(move |_, _| tx.send(()).unwrap())
        .start();
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap();
    w.content_sub = Some(sub);
}

#[then(expr = "relay {string} receives a REQ with h {string}, kinds {string}, and limit {int}")]
fn assert_content_req(w: &mut W, relay_str: String, h: String, kinds_csv: String, limit: usize) {
    let url = RelayUrl::parse(&relay_str).unwrap();
    let expected_kinds: BTreeSet<u16> = parse_csv(&kinds_csv)
        .into_iter()
        .map(|k| k.parse().unwrap())
        .collect();
    let reqs = w.transport.as_ref().unwrap().reqs();
    let h_tag = SingleLetterTag::from_char('h').unwrap();
    let matched = reqs.iter().any(|(relay, _, filters)| {
        *relay == url
            && filters.iter().any(|filter| {
                filter.generic_tags.get(&h_tag) == Some(&BTreeSet::from([h.clone()]))
                    && filter.kinds == Some(expected_kinds.clone())
                    && filter.limit == Some(limit)
            })
    });
    assert!(matched, "expected matching REQ on {url}, got {reqs:?}");
    if let Some(sub) = w.content_sub.take() {
        sub.stop();
    }
}

// ---------------------------------------------------------------------------
// Kind-10009 saved list steps (saved_lists.feature)
// ---------------------------------------------------------------------------

#[given("an empty saved simple-groups list")]
fn empty_saved_list(w: &mut W) {
    w.saved_list = List::new();
}

#[given(expr = "an existing undecrypted kind 10009 event by {word} with content {string} and rows")]
fn existing_undecrypted_list(w: &mut W, author: String, content: String, step: &Step) {
    let ev = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_LIST)
        .set_content(content)
        .add_tags(table_tags(step))
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    w.existing_list_event = Some(ev);
}

#[given(
    expr = "an existing decrypted kind 10009 event by {word} with public row {string} and encrypted rows"
)]
fn existing_decrypted_list(w: &mut W, author: String, public_row: String, step: &Step) {
    let ev = EventBuilder::new()
        .kind(KIND_SIMPLE_GROUP_LIST)
        .set_content("old-ciphertext")
        .tag(parse_tag(&public_row))
        .created_at(Timestamp::from_secs(1_000))
        .finalize(key(&author))
        .unwrap();
    let plaintext = serde_json::to_string(&table_rows(step)).unwrap();
    w.existing_decrypted_list = Some(Decrypted {
        event: ev,
        plaintext,
    });
}

#[when("a saved list starts from that undecrypted event")]
fn saved_list_from_undecrypted(w: &mut W) {
    w.saved_list = List::from(w.existing_list_event.as_ref().unwrap());
}

#[when("a saved list starts from that decrypted event")]
fn saved_list_from_decrypted(w: &mut W) {
    w.saved_list = List::from(w.existing_decrypted_list.as_ref().unwrap());
}

#[when(expr = "the saved list adds group {word} on {string}")]
fn saved_list_add_group(w: &mut W, id: String, relays: String) {
    let group = SimpleGroup::new(id, parse_csv(&relays)).unwrap();
    w.saved_list = std::mem::take(&mut w.saved_list).add_group(&group);
}

#[when(expr = "the saved list removes group {word} on {string}")]
fn saved_list_remove_group(w: &mut W, id: String, relays: String) {
    let group = SimpleGroup::new(id, parse_csv(&relays)).unwrap();
    w.saved_list = std::mem::take(&mut w.saved_list).remove_group(&group);
}

#[when(expr = "the saved list adds browser relay {string}")]
fn saved_list_add_relay(w: &mut W, relay: String) {
    let url = RelayUrl::parse(&relay).unwrap();
    w.saved_list = std::mem::take(&mut w.saved_list).add_relay(&url);
}

#[when("the saved list also carries a malformed group row")]
fn saved_list_add_malformed_row(w: &mut W) {
    w.saved_list = std::mem::take(&mut w.saved_list)
        .tag(Tag::parse(["group", "", "wss://pizza.example"]).unwrap());
}

#[when(expr = "the saved list adds private group {word} on {string}")]
fn saved_list_add_private_group(w: &mut W, id: String, relays: String) {
    let group = SimpleGroup::new(id, parse_csv(&relays)).unwrap();
    w.saved_list = std::mem::take(&mut w.saved_list).add_private_group(&group);
}

#[when(expr = "the saved list adds private browser relay {string}")]
fn saved_list_add_private_relay(w: &mut W, relay: String) {
    let url = RelayUrl::parse(&relay).unwrap();
    w.saved_list = std::mem::take(&mut w.saved_list).add_private_relay(&url);
}

#[when(expr = "the saved list is finalized for {word}")]
fn saved_list_finalize(w: &mut W, author: String) {
    w.finalized_list = Some(EventBuilder::from(w.saved_list.clone()).finalize(key(&author)));
}

#[when(expr = "the saved list is encrypted via fava and finalized for {word}")]
async fn saved_list_encrypt_and_finalize(w: &mut W, author: String) {
    let fava = w.fava.as_ref().unwrap();
    let encrypted = std::mem::take(&mut w.saved_list)
        .encrypt(fava)
        .await
        .expect("encrypt via fava");
    w.finalized_list = Some(EventBuilder::from(encrypted).finalize(key(&author)));
}

fn finalized_list_event(w: &W) -> &Event {
    w.finalized_list
        .as_ref()
        .expect("finalize saved list first")
        .as_ref()
        .expect("expected Ok finalized saved list")
}

#[then(expr = "saved list finalization succeeds with kind {int}")]
fn saved_list_succeeds(w: &mut W, kind: u16) {
    assert_eq!(finalized_list_event(w).kind, kind);
}

#[then("saved list finalization fails as unencrypted")]
fn saved_list_fails_unencrypted(w: &mut W) {
    assert_eq!(
        w.finalized_list.as_ref(),
        Some(&Err(BuildError::Unencrypted))
    );
}

#[then(expr = "the finalized saved list keeps content {string}")]
fn saved_list_content(w: &mut W, expected: String) {
    assert_eq!(finalized_list_event(w).content, expected);
}

#[then("the finalized saved list tags are")]
fn saved_list_tags(w: &mut W, step: &Step) {
    assert_eq!(finalized_list_event(w).tags.as_slice(), table_tags(step));
}

#[then(expr = "saved_simple_groups reports {int} groups saved by {word} on {string}")]
fn assert_saved_simple_groups(w: &mut W, count: usize, saver: String, relays_csv: String) {
    let saved = saved_simple_groups(finalized_list_event(w));
    assert_eq!(saved.len(), count);
    let expected_relays: Vec<RelayUrl> = parse_csv(&relays_csv)
        .into_iter()
        .map(|r| RelayUrl::parse(r).unwrap())
        .collect();
    let actual_relays: Vec<RelayUrl> = saved
        .iter()
        .map(|(pk, group)| {
            assert_eq!(*pk, key(&saver));
            assert_eq!(group.relays().len(), 1);
            group.relays()[0].clone()
        })
        .collect();
    assert_eq!(actual_relays, expected_relays);
}

#[then(
    expr = "decrypting the finalized saved list via fava preserves unknown encrypted row {string}"
)]
async fn decrypt_preserves_unknown_row(w: &mut W, row_json: String) {
    let fava = w.fava.as_ref().unwrap();
    let decrypted = fava.decrypt(finalized_list_event(w)).await.unwrap();
    let rows: serde_json::Value = serde_json::from_str(&decrypted.plaintext).unwrap();
    let expected: serde_json::Value = serde_json::from_str(&row_json).unwrap();
    assert!(
        rows.as_array().expect("JSON array").contains(&expected),
        "expected {expected} in {rows}"
    );
    w.existing_decrypted_list = Some(decrypted);
}

#[then(expr = "the decrypted saved list exposes groups {string} and relay {string}")]
fn decrypted_list_exposes(w: &mut W, groups_csv: String, relay_str: String) {
    let list = List::from(w.existing_decrypted_list.as_ref().unwrap());
    let actual_ids: Vec<String> = list
        .private_groups()
        .expect("decrypted list exposes private groups")
        .into_iter()
        .map(|g| g.id().to_owned())
        .collect();
    let expected_ids: Vec<String> = parse_csv(&groups_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(actual_ids, expected_ids);
    assert_eq!(
        list.private_relays(),
        Some(vec![RelayUrl::parse(&relay_str).unwrap()])
    );
}

// ---------------------------------------------------------------------------
// Reactive composition steps (composition.feature)
// ---------------------------------------------------------------------------

#[given(expr = "a reactive composition runtime where {word} follows {word} and {word} on {string}")]
async fn composition_runtime_follows(
    w: &mut W,
    owner_name: String,
    first_follow: String,
    second_follow: String,
    discovery_str: String,
) {
    let transport = MockTransport::new();
    let discovery = RelayUrl::parse(&discovery_str).unwrap();
    let owner = account(&owner_name);
    let follow_ev = signed_follows(&owner, &[key(&first_follow), key(&second_follow)], 1).await;
    transport.relay(&discovery).store([follow_ev]);
    let fava = make_fava(&transport);
    fava.log_in(owner.signer());
    w.transport = Some(transport);
    w.fava = Some(fava);
}

#[given(
    expr = "{word} bookmarks {word} on {string} with metadata {string} and administers {word} on {string} without metadata"
)]
async fn composition_alice_groups(
    w: &mut W,
    person_name: String,
    saved_id: String,
    red_str: String,
    meta_name: String,
    admin_id: String,
    blue_str: String,
) {
    let transport = w.transport.as_ref().unwrap();
    let discovery = RelayUrl::parse("wss://discovery.example").unwrap();
    let red = RelayUrl::parse(&red_str).unwrap();
    let blue = RelayUrl::parse(&blue_str).unwrap();
    let person = account(&person_name);
    let host_signer = account("comp-host");

    let saved_group = SimpleGroup::new(&saved_id, [red.as_str()]).unwrap();
    let admin_group = SimpleGroup::new(&admin_id, [blue.as_str()]).unwrap();
    w.groups.insert(saved_id.clone(), saved_group.clone());
    w.groups.insert(admin_id.clone(), admin_group);

    let bm = signed_bookmarks(&person, &[&saved_group], 1).await;
    transport.relay(&discovery).store([bm]);

    let meta = signed_state(
        &host_signer,
        KIND_SIMPLE_GROUP_METADATA,
        &saved_id,
        [Tag::custom("name", [meta_name])],
        10,
    )
    .await;
    transport.relay(&red).store([meta]);

    let admins = signed_state(
        &host_signer,
        KIND_SIMPLE_GROUP_ADMINS,
        &admin_id,
        [Tag::public_key(person.public_key())],
        10,
    )
    .await;
    transport.relay(&blue).store([admins]);
}

#[given(expr = "{word} is a member of {word} on {string}")]
async fn composition_bob_member(
    w: &mut W,
    person_name: String,
    member_id: String,
    blue_str: String,
) {
    let transport = w.transport.as_ref().unwrap();
    let blue = RelayUrl::parse(&blue_str).unwrap();
    let host_signer = account("comp-host");
    let group = SimpleGroup::new(&member_id, [blue.as_str()]).unwrap();
    w.groups.insert(member_id.clone(), group);
    let members = signed_state(
        &host_signer,
        KIND_SIMPLE_GROUP_MEMBERS,
        &member_id,
        [Tag::public_key(key(&person_name))],
        10,
    )
    .await;
    transport.relay(&blue).store([members]);
}

#[given(
    expr = "posts exist in {word}, {word}, {word}, plus a wrong-relay fork of {word} on {string}"
)]
async fn composition_posts(
    w: &mut W,
    saved_id: String,
    admin_id: String,
    member_id: String,
    fork_id: String,
    wrong_relay_str: String,
) {
    let transport = w.transport.as_ref().unwrap();
    let author = account("comp-author");
    let red = w.groups[&saved_id].relays()[0].clone();
    let blue = w.groups[&admin_id].relays()[0].clone();
    let wrong = RelayUrl::parse(&wrong_relay_str).unwrap();

    transport
        .relay(&red)
        .store([signed_group_post(&author, &saved_id, "saved-post", 20).await]);
    transport.relay(&blue).store([
        signed_group_post(&author, &admin_id, "admin-post", 21).await,
        signed_group_post(&author, &member_id, "member-post", 22).await,
    ]);
    transport
        .relay(&wrong)
        .store([signed_group_post(&author, &fork_id, "wrong-fork", 23).await]);
}

#[when(
    "I compose the bookmarked-or-admined metadata list and bookmarked-or-admined-or-membered feed"
)]
fn compose_list_and_feed(w: &mut W) {
    let fava = w.fava.as_ref().unwrap();
    let discovery = RelayUrl::parse("wss://discovery.example").unwrap();
    let hosts = [
        RelayUrl::parse("wss://red.example").unwrap(),
        RelayUrl::parse("wss://blue.example").unwrap(),
    ];

    let people = fava.follows(fava.current_pubkey());
    let bookmarked = simple_groups_saved_by(fava, people.clone());
    let admined = simple_groups_admined_by(fava, people.clone(), hosts.clone());
    let membered = simple_groups_membered_by(fava, people, hosts);

    let list = bookmarked
        .clone()
        .union(admined.clone())
        .with_metadata(fava)
        .on_relays([discovery.clone()])
        .start();

    let related = bookmarked
        .union(admined)
        .union(membered)
        .on_relays([discovery]);
    let feed = Feed::new(related.content_subscriptions(fava, |filter| filter.kinds(1).limit(50)));

    w.composition_list = Some(list);
    w.composition_feed = Some(feed);
}

#[then(expr = "the enriched group list contains {string} and {string}")]
async fn assert_enriched_list_contains(w: &mut W, first: String, second: String) {
    let parse_triple = |s: &str| {
        let trimmed = s.trim().trim_start_matches('(').trim_end_matches(')');
        let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
        let meta = if parts[2] == "none" {
            None
        } else {
            Some(parts[2].to_owned())
        };
        (key(parts[0]), parts[1].to_owned(), meta)
    };
    let expected = BTreeSet::from([parse_triple(&first), parse_triple(&second)]);
    let live = w.composition_list.as_ref().unwrap().live();
    until(live, move |rows| {
        let actual: BTreeSet<(PublicKey, String, Option<String>)> = rows
            .iter()
            .map(|(pk, group, meta)| {
                (
                    *pk,
                    group.id().to_owned(),
                    meta.as_ref().and_then(|m| m.name.clone()),
                )
            })
            .collect();
        actual == expected
    })
    .await;
}

#[then(expr = "the composed feed contains posts {string} and excludes {string}")]
async fn assert_feed_contains_and_excludes(w: &mut W, expected_csv: String, excluded: String) {
    let expected: BTreeSet<String> = parse_csv(&expected_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let live = w.composition_feed.as_ref().unwrap().events();
    until(live, move |events| {
        let actual: BTreeSet<String> = events.iter().map(|e| e.content.clone()).collect();
        actual == expected && !actual.contains(&excluded)
    })
    .await;
}

#[when(expr = "{word} unfollows {word} on {string}")]
async fn owner_unfollows(w: &mut W, owner_name: String, _removed: String, discovery_str: String) {
    let discovery = RelayUrl::parse(&discovery_str).unwrap();
    let updated = signed_follows(&account(&owner_name), &[key("bob")], 2).await;
    w.transport
        .as_ref()
        .unwrap()
        .relay(&discovery)
        .push(updated)
        .await;
}

#[then("the enriched group list becomes empty")]
async fn assert_enriched_list_empty(w: &mut W) {
    let live = w.composition_list.as_ref().unwrap().live();
    until(live, |rows| rows.is_empty()).await;
}

#[then(expr = "the composed feed contains posts {string}")]
async fn assert_feed_contains(w: &mut W, expected_csv: String) {
    let expected: BTreeSet<String> = parse_csv(&expected_csv)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let live = w.composition_feed.as_ref().unwrap().events();
    until(live, move |events| {
        let actual: BTreeSet<String> = events.iter().map(|e| e.content.clone()).collect();
        actual == expected
    })
    .await;
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
