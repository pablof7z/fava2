use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava::{
    Fava, Item, LiveFilter, Match, RelayReply, RelayStatus, Request, Results, Subscription,
};
use fava_accounts::Accounts;
use fava_event_model::Source;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_follows::follows;
use fava_live::{Live, Value};
use fava_publications::{DeliveryState, MemoryPublicationStore, Publications};
use fava_router_fallback::Fallback;
use fava_router_outbox::Outbox;
use fava_routing::Routers;
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag,
    Timestamp,
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RELAYS: usize = 3;
const RELAY_LIMIT: usize = 20;
const RELAY_WINDOW_SECONDS: u64 = 3_600;

type App = Fava<MemoryPublicationStore, SqliteEventStore>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

fn event_store() -> Result<SqliteEventStore, Box<dyn Error>> {
    let path = std::env::temp_dir().join(format!(
        "fava2-relay-query-routing-{}-{}.db",
        std::process::id(),
        NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(SqliteEventStore::create(path, Default::default())?)
}

struct Options {
    fixture: RelayUrl,
    indexer: RelayUrl,
    fallback: RelayUrl,
    message: String,
    relays: Vec<RelayUrl>,
}

fn usage() -> &'static str {
    "usage: fava2-relay-query-routing-explorer [--message TEXT] [--relay wss://RELAY]..."
}

fn loopback_env(name: &str) -> Result<RelayUrl, Box<dyn Error>> {
    let relay: RelayUrl = std::env::var(name)
        .map_err(|_| io::Error::other(format!("{name} must name an owned fixture")))?
        .parse()?;
    if !relay.as_str().starts_with("ws://127.0.0.1:")
        && !relay.as_str().starts_with("ws://localhost:")
    {
        return Err(io::Error::other(format!("{name} must be a loopback ws:// URL")).into());
    }
    Ok(relay)
}

fn options() -> Result<Options, Box<dyn Error>> {
    let fixture = loopback_env("FAVA_E2E_RELAY_URL")?;
    let indexer = loopback_env("FAVA_E2E_INDEXER_URL")?;
    let fallback = loopback_env("FAVA_E2E_FALLBACK_URL")?;
    let mut message = format!("fava2 disposable relay round trip {}", std::process::id());
    let mut relays = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--message" => message = args.next().ok_or_else(|| io::Error::other(usage()))?,
            "--relay" => {
                let relay: RelayUrl = args
                    .next()
                    .ok_or_else(|| io::Error::other(usage()))?
                    .parse()?;
                if !relay.as_str().starts_with("wss://") {
                    return Err(io::Error::other("--relay requires wss://").into());
                }
                relays.push(relay);
            }
            "--help" | "-h" => {
                println!("{}", usage());
                std::process::exit(0);
            }
            _ => return Err(io::Error::other(usage()).into()),
        }
    }
    if relays.len() > MAX_RELAYS {
        return Err(io::Error::other("at most three --relay values are allowed").into());
    }
    Ok(Options {
        fixture,
        indexer,
        fallback,
        message,
        relays,
    })
}

fn assembly() -> Result<App, Box<dyn Error>> {
    let accounts = Accounts::new();
    let events = Events::new(event_store()?);
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    Ok(Fava::new(accounts, events, publications))
}

fn routed_assembly(indexer: RelayUrl, fallback: RelayUrl) -> Result<App, Box<dyn Error>> {
    let accounts = Accounts::new();
    let events = Events::new(event_store()?);
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    Ok(
        Fava::new(accounts, events, publications).routers(move |fava| {
            Routers::new()
                .with(Outbox::new(fava, [indexer]))
                .with(Fallback::new([fallback]))
        }),
    )
}

async fn observe_document(fava: &App, relay: RelayUrl) -> Result<(), Box<dyn Error>> {
    let document = fava.relays().relay(relay.clone()).nip11();
    let mut changes = document.changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            match document.snapshot().as_ref() {
                None => {
                    changes
                        .changed()
                        .await
                        .map_err(|_| io::Error::other("relay document observation closed"))?;
                }
                Some(Ok(document)) => {
                    let name = document
                        .fields
                        .get("name")
                        .and_then(|value| value.as_str())
                        .unwrap_or("-");
                    println!(
                        "local document relay={} state=present name={:?}",
                        relay, name
                    );
                    return Ok(());
                }
                Some(Err(reason)) => {
                    return Err(io::Error::other(format!(
                        "owned relay NIP-11 request failed: {reason}"
                    )));
                }
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("owned relay NIP-11 request exceeded ten seconds"))??;
    Ok(())
}

async fn publish_owned(fava: &App, relay: &RelayUrl, event: Event) -> Result<(), Box<dyn Error>> {
    let publication = fava.to([relay.clone()]).publish(event)?;
    let mut changes = publication.subscribe_changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if let Some(delivery) = state
                .deliveries()
                .find(|delivery| delivery.relay() == relay)
            {
                match delivery.state() {
                    DeliveryState::Accepted { .. } => return Ok(()),
                    DeliveryState::Waiting => {}
                    ended => {
                        return Err(io::Error::other(format!(
                            "fixture delivery ended as {ended:?}"
                        )));
                    }
                }
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other("publication observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("fixture publication exceeded ten seconds"))??;
    Ok(())
}

/// The relays the cache factually saw each of `ids` on, from one snapshot.
fn occurrences(
    fava: &App,
    ids: impl IntoIterator<Item = EventId>,
) -> Result<BTreeMap<EventId, BTreeSet<RelayUrl>>, io::Error> {
    let ids = ids.into_iter().collect::<Vec<_>>();
    let subscription = fava
        .subscribe(
            Request::new([Filter::new().ids(ids.clone())]).only_from(Live::fixed(BTreeSet::new())),
        )
        .map_err(|error| {
            io::Error::other(format!("reading stored event sources failed: {error}"))
        })?;
    let results = subscription.live().snapshot();
    Ok(ids
        .into_iter()
        .map(|id| {
            let seen = results
                .events
                .get(&id)
                .map(|event| {
                    event
                        .sources()
                        .iter()
                        .filter_map(|source| match source {
                            Source::Relay(relay) => Some(relay.clone()),
                            Source::Local => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            (id, seen)
        })
        .collect())
}

fn joined(relays: &BTreeSet<RelayUrl>) -> String {
    relays
        .iter()
        .map(RelayUrl::as_str)
        .collect::<Vec<_>>()
        .join(",")
}

/// A relay's answer to the subscription's current REQs on it.
fn reply_name(reply: &RelayReply) -> &'static str {
    match &reply.status {
        RelayStatus::WaitingRelay => "waiting-relay",
        RelayStatus::Asked => "asked",
        RelayStatus::Eosed => "eose",
        RelayStatus::Closed(_) => "closed",
    }
}

/// A relay's CLOSED message or a failed cache read fails the observation; a
/// relay that has not answered yet does not.
fn failure(results: &Results) -> Result<(), io::Error> {
    if let Some((relay, message)) =
        results
            .relays
            .iter()
            .find_map(|(relay, reply)| match &reply.status {
                RelayStatus::Closed(message) => Some((relay, message)),
                _ => None,
            })
    {
        return Err(io::Error::other(format!(
            "{relay} closed the query: {message}"
        )));
    }
    if let Some(reason) = &results.error {
        return Err(io::Error::other(format!("subscription failed: {reason}")));
    }
    Ok(())
}

fn event_ids(results: &Results) -> BTreeSet<EventId> {
    results.events.keys().copied().collect()
}

/// Waits until `done` holds for the subscription's results.
async fn wait_for(
    live: &Live<Results>,
    what: &str,
    mut done: impl FnMut(&Results) -> Result<bool, io::Error>,
) -> Result<Arc<Results>, Box<dyn Error>> {
    let mut changes = live.changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let results = live.snapshot();
            failure(&results)?;
            if done(&results)? {
                return Ok::<_, io::Error>(results);
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other(format!("{what} observation closed")))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{what} exceeded ten seconds")))?
    .map_err(Into::into)
}

/// What reaches a subscription asking only `relay`, up to its EOSE.
async fn relay_sent(
    fava: &App,
    relay: &RelayUrl,
    filter: Filter,
) -> Result<Vec<Arc<Event>>, Box<dyn Error>> {
    let mut subscription = fava.subscribe(
        Request::new([filter.clone()]).only_from(Live::fixed(BTreeSet::from([relay.clone()]))),
    )?;
    let source = Source::Relay(relay.clone());
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            match subscription.next().await {
                Some(Item::Eose(answered)) if answered == *relay => return Ok(()),
                Some(Item::Closed {
                    relay: closed,
                    message,
                }) if closed == *relay => {
                    return Err(io::Error::other(format!(
                        "{relay} closed the REQ before EOSE: {message}"
                    )));
                }
                Some(_) => {}
                None => return Err(io::Error::other("subscription ended before EOSE")),
            }
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{relay} sent no EOSE within ten seconds")))??;
    let cached =
        fava.subscribe(Request::new([filter]).only_from(Live::fixed(BTreeSet::<RelayUrl>::new())))?;
    Ok(cached
        .live()
        .snapshot()
        .events
        .values()
        .filter(|event| event.sources().contains(&source))
        .filter_map(|event| match event {
            Match::Signed(event) => Some(event.event_arc()),
            Match::Unsigned(_, _) => None,
        })
        .collect())
}

/// Waits for `relay`'s EOSE to the request as it stands now, and for exactly
/// `expected` in the results.
async fn wait_for_ids(
    subscription: &mut Subscription,
    relay: &RelayUrl,
    expected: &BTreeSet<EventId>,
) -> Result<Arc<Results>, Box<dyn Error>> {
    let live = subscription.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        let mut answered = false;
        loop {
            let results = live.snapshot();
            failure(&results)?;
            if answered && event_ids(&results) == *expected {
                return Ok::<_, io::Error>(results);
            }
            match subscription.next().await {
                Some(Item::Eose(from)) if from == *relay => answered = true,
                Some(Item::Closed { relay, message }) => {
                    return Err(io::Error::other(format!(
                        "{relay} closed the query: {message}"
                    )));
                }
                Some(_) => {}
                None => return Err(io::Error::other("query observation closed")),
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("query observation exceeded ten seconds"))?
    .map_err(Into::into)
}

fn print_query_state(
    fava: &App,
    stage: &str,
    results: &Results,
    roles: &[(EventId, &str)],
) -> Result<(), Box<dyn Error>> {
    println!(
        "typed query stage={} events={}",
        stage,
        results.events.len()
    );
    let seen = occurrences(fava, results.events.keys().copied())?;
    for event in results.events.values() {
        let role = roles
            .iter()
            .find_map(|(id, role)| (*id == event.id()).then_some(*role))
            .unwrap_or("unknown");
        println!(
            "typed event role={} id={} created_at={} occurrences=[{}]",
            role,
            event.id(),
            event.created_at().as_secs(),
            joined(&seen[&event.id()])
        );
    }
    Ok(())
}

async fn local_round_trip(
    fava: &App,
    relay: RelayUrl,
    message: String,
) -> Result<(), Box<dyn Error>> {
    let event = EventBuilder::new(Kind::TextNote, message).finalize(&Keys::generate())?;
    publish_owned(fava, &relay, event.clone()).await?;
    println!(
        "local publish relay={} event_id={} delivery=accepted",
        relay, event.id
    );

    let sent = relay_sent(fava, &relay, Filter::new().id(event.id).limit(1)).await?;
    if sent.iter().map(|sent| sent.id).collect::<Vec<_>>() != [event.id] {
        return Err(
            io::Error::other("the fixture relay did not send back the published event").into(),
        );
    }
    let seen = occurrences(fava, [event.id])?;
    println!(
        "local read relay={} event_id={} reply=eose occurrences={}",
        relay,
        event.id,
        seen[&event.id].len()
    );
    Ok(())
}

async fn typed_query_scenario(fava: &App, relay: RelayUrl) -> Result<(), Box<dyn Error>> {
    let viewer = Keys::generate();
    let direct = Keys::generate();
    let old_follow = Keys::generate();
    let new_follow = Keys::generate();
    let base = Timestamp::now().as_secs().saturating_sub(1);

    let direct_note = EventBuilder::new(Kind::TextNote, "direct")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(3)))
        .finalize(&direct)?;
    let old_note = EventBuilder::new(Kind::TextNote, "old follow")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(2)))
        .finalize(&old_follow)?;
    let new_note = EventBuilder::new(Kind::TextNote, "new follow")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(1)))
        .finalize(&new_follow)?;
    let old_list = EventBuilder::new(Kind::ContactList, "")
        .tag(Tag::public_key(old_follow.public_key()))
        .custom_created_at(Timestamp::from_secs(base))
        .finalize(&viewer)?;

    for event in [&direct_note, &old_note, &new_note, &old_list] {
        publish_owned(fava, &relay, event.clone()).await?;
    }
    let lists = Filter::new()
        .kind(Kind::ContactList)
        .author(viewer.public_key());
    let sent = relay_sent(fava, &relay, lists.clone()).await?;
    if !sent.iter().any(|list| list.id == old_list.id) {
        return Err(
            io::Error::other("the fixture relay did not send the viewer's follow list").into(),
        );
    }

    // Three author branches as one live set: a fixed author, a live author
    // that starts as the same key, and the keys the viewer follows.
    let followed = follows(fava, Live::fixed(BTreeSet::from([viewer.public_key()])))?;
    let live_author = Value::new(direct.public_key());
    let authors = Live::fixed(BTreeSet::from([direct.public_key()]))
        .zip(&live_author.live())
        .zip(&followed)
        .map(|(chosen, followed)| {
            let (fixed, live) = &**chosen;
            fixed
                .iter()
                .copied()
                .chain([**live])
                .chain(followed.iter().copied())
                .collect::<BTreeSet<PublicKey>>()
        });
    let mut subscription = fava.subscribe(
        Request::new([LiveFilter::from(Filter::new().kind(Kind::TextNote)).authors(authors)])
            .only_from(Live::fixed(BTreeSet::from([relay.clone()]))),
    )?;
    let roles = [
        (direct_note.id, "direct"),
        (old_note.id, "old-follow"),
        (new_note.id, "new-follow"),
    ];

    let initial = wait_for_ids(
        &mut subscription,
        &relay,
        &BTreeSet::from([direct_note.id, old_note.id]),
    )
    .await?;
    print_query_state(fava, "initial", &initial, &roles)?;

    let new_list = EventBuilder::new(Kind::ContactList, "")
        .tag(Tag::public_key(new_follow.public_key()))
        .custom_created_at(Timestamp::from_secs(base + 1))
        .finalize(&viewer)?;
    publish_owned(fava, &relay, new_list.clone()).await?;
    let sent = relay_sent(fava, &relay, lists).await?;
    if !sent.iter().any(|list| list.id == new_list.id) {
        return Err(
            io::Error::other("the fixture relay did not send the replacing follow list").into(),
        );
    }
    let replaced = wait_for_ids(
        &mut subscription,
        &relay,
        &BTreeSet::from([direct_note.id, new_note.id]),
    )
    .await?;
    print_query_state(fava, "follow-replaced", &replaced, &roles)?;

    live_author.set(old_follow.public_key())?;
    let live_changed = wait_for_ids(
        &mut subscription,
        &relay,
        &BTreeSet::from([direct_note.id, old_note.id, new_note.id]),
    )
    .await?;
    print_query_state(fava, "live-author-changed", &live_changed, &roles)?;
    Ok(())
}

struct RoutingData {
    ordinary_author: PublicKey,
    ordinary_note: Event,
    empty_author: PublicKey,
    empty_note: Event,
}

async fn seed_routing_data(
    indexer: &RelayUrl,
    ordinary: &RelayUrl,
    fallback: &RelayUrl,
) -> Result<RoutingData, Box<dyn Error>> {
    let ordinary_author = Keys::generate();
    let empty_author = Keys::generate();
    let base = Timestamp::now().as_secs().saturating_sub(1);
    let ordinary_note = EventBuilder::new(Kind::TextNote, "routing ordinary")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(3)))
        .finalize(&ordinary_author)?;
    let empty_note = EventBuilder::new(Kind::TextNote, "routing empty discovery")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(2)))
        .finalize(&empty_author)?;
    let ordinary_url = ordinary.to_string();
    let relay_list = EventBuilder::new(Kind::RelayList, "")
        .tag(Tag::parse(["r", ordinary_url.as_str(), "write"])?)
        .custom_created_at(Timestamp::from_secs(base))
        .finalize(&ordinary_author)?;

    let seeder = assembly()?;
    publish_owned(&seeder, ordinary, ordinary_note.clone()).await?;
    publish_owned(&seeder, indexer, relay_list).await?;
    publish_owned(&seeder, fallback, empty_note.clone()).await?;
    seeder.shutdown().await;

    Ok(RoutingData {
        ordinary_author: ordinary_author.public_key(),
        ordinary_note,
        empty_author: empty_author.public_key(),
        empty_note,
    })
}

#[derive(Clone, Copy)]
enum RoutingExpectation {
    /// The author's kind-10002 list is on the indexer: Outbox adds its relay
    /// beside the fallback that covered the author before the list arrived.
    Ordinary,
    /// No list anywhere: only the fallback ever covers the author.
    NoRelayList,
}

impl RoutingExpectation {
    fn name(self) -> &'static str {
        match self {
            Self::Ordinary => "ordinary",
            Self::NoRelayList => "no-relay-list",
        }
    }
}

fn asked_relays(results: &Results) -> BTreeSet<RelayUrl> {
    results.relays.keys().cloned().collect()
}

/// The ids of every kind-1 note in the cache, wherever it came from.
fn cached_notes(fava: &App) -> Result<BTreeSet<EventId>, io::Error> {
    let subscription = fava
        .subscribe(
            Request::new([Filter::new().kind(Kind::TextNote)])
                .only_from(Live::fixed(BTreeSet::new())),
        )
        .map_err(|error| io::Error::other(format!("reading stored notes failed: {error}")))?;
    Ok(subscription
        .live()
        .snapshot()
        .events
        .keys()
        .copied()
        .collect())
}

struct RoutedReadCase<'a> {
    indexer: RelayUrl,
    fallback: RelayUrl,
    /// Every relay the subscription must finally ask.
    relays: BTreeSet<RelayUrl>,
    /// The one relay the fixture event actually lives on.
    occurrence: RelayUrl,
    author: PublicKey,
    event: &'a Event,
    expectation: RoutingExpectation,
    role: &'static str,
}

async fn routed_read_case(case: RoutedReadCase<'_>) -> Result<(), Box<dyn Error>> {
    let name = case.expectation.name();
    let fava = routed_assembly(case.indexer, case.fallback.clone())?;
    let subscription = fava.subscribe(Filter::new().kind(Kind::TextNote).author(case.author))?;
    let live = subscription.live();
    // Routers answer from memory when the route opens. With an empty cache
    // Outbox covers no one yet, so the first relay the subscription asks is
    // the fallback alone, before the indexer has answered.
    let opened = wait_for(&live, &format!("{name} routing open"), |results| {
        Ok(!results.relays.is_empty())
    })
    .await?;
    let asked = asked_relays(&opened);
    if asked != BTreeSet::from([case.fallback.clone()]) {
        return Err(io::Error::other(format!(
            "{name} subscription did not ask the fallback alone when its route opened: [{}]",
            joined(&asked)
        ))
        .into());
    }
    println!(
        "routing opened case={} relays=[{}] fallback=selected",
        name,
        joined(&asked)
    );

    // Finally: exactly the expected relays asked, each has sent EOSE, the
    // note is the one result and was seen only where it lives, and no relay
    // sent a note by anyone else.
    let expected = BTreeSet::from([case.event.id]);
    let finished = wait_for(&live, &format!("{name} routing case"), |results| {
        if asked_relays(results) != case.relays || !results.eose {
            return Ok(false);
        }
        let notes = cached_notes(&fava)?;
        if !notes.is_subset(&expected) {
            return Err(io::Error::other(format!(
                "{name} relays sent {} notes that are not the author's",
                notes.difference(&expected).count()
            )));
        }
        Ok(event_ids(results) == expected
            && occurrences(&fava, [case.event.id])?[&case.event.id]
                == BTreeSet::from([case.occurrence.clone()]))
    })
    .await?;
    for (relay, reply) in &finished.relays {
        println!(
            "routing relay case={} relay={} reply={}",
            name,
            relay,
            reply_name(reply)
        );
    }
    let Some(event) = finished.events.values().next() else {
        return Err(io::Error::other("routed event is absent").into());
    };
    let seen = occurrences(&fava, [event.id()])?;
    println!(
        "routing event case={} role={} id={} created_at={} occurrences=[{}] cached_notes={}",
        name,
        case.role,
        event.id(),
        event.created_at().as_secs(),
        joined(&seen[&event.id()]),
        cached_notes(&fava)?.len()
    );
    drop((live, subscription));
    fava.shutdown().await;
    Ok(())
}

async fn routing_scenarios(
    indexer: RelayUrl,
    ordinary: RelayUrl,
    fallback: RelayUrl,
) -> Result<(), Box<dyn Error>> {
    let data = seed_routing_data(&indexer, &ordinary, &fallback).await?;
    // Routes only grow: the fallback that covered the author before the list
    // arrived stays beside the author's own relay.
    routed_read_case(RoutedReadCase {
        indexer: indexer.clone(),
        fallback: fallback.clone(),
        relays: BTreeSet::from([fallback.clone(), ordinary.clone()]),
        occurrence: ordinary,
        author: data.ordinary_author,
        event: &data.ordinary_note,
        expectation: RoutingExpectation::Ordinary,
        role: "ordinary",
    })
    .await?;
    routed_read_case(RoutedReadCase {
        indexer,
        fallback: fallback.clone(),
        relays: BTreeSet::from([fallback.clone()]),
        occurrence: fallback.clone(),
        author: data.empty_author,
        event: &data.empty_note,
        expectation: RoutingExpectation::NoRelayList,
        role: "fallback",
    })
    .await?;
    Ok(())
}

async fn bounded_read(fava: &App, relay: RelayUrl) -> Result<(), Box<dyn Error>> {
    let since = Timestamp::from_secs(
        Timestamp::now()
            .as_secs()
            .saturating_sub(RELAY_WINDOW_SECONDS),
    );
    let sent = relay_sent(
        fava,
        &relay,
        Filter::new()
            .kind(Kind::TextNote)
            .since(since)
            .limit(RELAY_LIMIT),
    )
    .await?;
    println!(
        "relay read relay={} since={} limit={} reply=eose events={} writes=none",
        relay,
        since.as_secs(),
        RELAY_LIMIT,
        sent.len()
    );
    let seen = occurrences(fava, sent.iter().map(|event| event.id))?;
    for event in &sent {
        println!(
            "public event id={} created_at={} occurrences=[{}]",
            event.id,
            event.created_at.as_secs(),
            joined(&seen[&event.id])
        );
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let options = options()?;
    let fava = assembly()?;
    observe_document(&fava, options.fixture.clone()).await?;
    local_round_trip(&fava, options.fixture.clone(), options.message).await?;
    typed_query_scenario(&fava, options.fixture.clone()).await?;
    for relay in options.relays {
        bounded_read(&fava, relay).await?;
    }
    fava.shutdown().await;
    drop(fava);
    routing_scenarios(options.indexer, options.fixture, options.fallback).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        MAX_RELAYS, OPERATION_TIMEOUT, RELAY_LIMIT, RELAY_WINDOW_SECONDS, failure, reply_name,
    };
    use fava::{RelayReply, RelayStatus, Results};
    use nostr::prelude::RelayUrl;

    #[test]
    fn network_bounds_are_explicit() {
        assert_eq!(MAX_RELAYS, 3);
        assert_eq!(RELAY_LIMIT, 20);
        assert_eq!(RELAY_WINDOW_SECONDS, 3_600);
        assert_eq!(OPERATION_TIMEOUT.as_secs(), 10);
    }

    #[test]
    fn only_a_closed_message_fails_a_relay_reply() {
        let relay: RelayUrl = "ws://127.0.0.1:1".parse().unwrap();
        let results = |reply: RelayReply| Results {
            relays: BTreeMap::from([(relay.clone(), reply)]),
            ..Results::default()
        };

        let pending = RelayReply::default();
        assert_eq!(reply_name(&pending), "waiting-relay");
        assert!(failure(&results(pending)).is_ok());

        let eose = RelayReply {
            status: RelayStatus::Eosed,
            eose: true,
            ..RelayReply::default()
        };
        assert_eq!(reply_name(&eose), "eose");
        assert!(failure(&results(eose)).is_ok());

        let closed = RelayReply {
            closed: Some("error: controlled failure".into()),
            status: RelayStatus::Closed("error: controlled failure".into()),
            ..RelayReply::default()
        };
        assert_eq!(reply_name(&closed), "closed");
        assert!(failure(&results(closed)).is_err());
    }
}
