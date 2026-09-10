use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{EventRecord, Events, RelayUrl};
use fava_follows::followed_keys;
use fava_live::Value;
use fava_publications::{DeliveryState, MemoryPublicationStore, Publications};
use fava_queries::{
    InitialResponse, InitialResponseOutcome, Query, QueryValue, SourceKind, ValueAssociation,
};
use fava_relays::RelayDocumentState;
use fava_router_fallback::Fallback;
use fava_router_outbox::Outbox;
use fava_routing::{
    ContributionMode, ContributionOutcome, DestinationReason, Route, RouteState, Routers,
    SupportingWork,
};
use fava_subscriptions::{Subscription, SubscriptionState};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp,
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RELAYS: usize = 3;
const RELAY_LIMIT: usize = 20;
const RELAY_WINDOW_SECONDS: u64 = 3_600;

type App = Fava<MemoryPublicationStore, MemoryEventStore>;

struct Options {
    fixture: RelayUrl,
    indexer: RelayUrl,
    fallback: RelayUrl,
    failure_indexer: RelayUrl,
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
    let failure_indexer = loopback_env("FAVA_E2E_FAILURE_INDEXER_URL")?;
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
        failure_indexer,
        message,
        relays,
    })
}

fn assembly() -> Result<App, Box<dyn Error>> {
    let accounts = Accounts::new();
    let events = Events::new(MemoryEventStore::new())?;
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    Ok(Fava::new(accounts, events, publications))
}

fn routed_assembly(indexer: RelayUrl, fallback: RelayUrl) -> Result<App, Box<dyn Error>> {
    let accounts = Accounts::new();
    let events = Events::new(MemoryEventStore::new())?;
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    Ok(Fava::with_routing(
        accounts,
        events,
        publications,
        Routers::new()
            .with(Outbox::new([indexer]))
            .with(Fallback::new([fallback])),
    ))
}

async fn observe_document(fava: &App, relay: RelayUrl) -> Result<(), Box<dyn Error>> {
    let document = fava.relay_document(relay.clone());
    let mut live = document.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            match document.snapshot().as_ref() {
                RelayDocumentState::Loading => {
                    live.changed()
                        .await
                        .map_err(|_| io::Error::other("relay document observation closed"))?;
                }
                RelayDocumentState::Present(document) => {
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
                RelayDocumentState::Missing => {
                    return Err(io::Error::other("owned relay has no NIP-11 document"));
                }
                RelayDocumentState::Failed { reason } => {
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
                    DeliveryState::Accepted => return Ok(()),
                    DeliveryState::Refused | DeliveryState::Stopped => {
                        return Err(io::Error::other(format!(
                            "fixture delivery ended as {:?}",
                            delivery.state()
                        )));
                    }
                    DeliveryState::Waiting => {}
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

fn accepted_record(value: &QueryValue<Event>) -> Result<&EventRecord, io::Error> {
    value
        .associations()
        .iter()
        .find_map(ValueAssociation::accepted_record)
        .ok_or_else(|| io::Error::other("accepted event has no factual record association"))
}

fn matching_ids(state: &SubscriptionState<Event>) -> BTreeSet<EventId> {
    state
        .accepted()
        .values()
        .iter()
        .map(|value| value.value().id)
        .collect()
}

fn relay_sources_ready<T>(
    state: &SubscriptionState<T>,
    relay: &RelayUrl,
) -> Result<bool, io::Error> {
    let matching = state
        .accepted()
        .sources()
        .iter()
        .filter(|source| matches!(source.kind(), SourceKind::Relay { relay: source_relay } if source_relay == relay))
        .collect::<Vec<_>>();
    if matching.is_empty() {
        return Ok(false);
    }
    for source in &matching {
        if let Some(failure) = source.failure() {
            return Err(io::Error::other(format!("relay query failed: {failure:?}")));
        }
        if source.is_unfinished() {
            if let Some(interruption) = source.interruption() {
                return Err(io::Error::other(format!(
                    "relay query was interrupted before EOSE: {}",
                    interruption.reason
                )));
            }
            if source.is_closed() {
                return Err(io::Error::other("relay query closed before EOSE"));
            }
        }
        match source.initial_response() {
            InitialResponse::NotApplicable | InitialResponse::Pending => {}
            InitialResponse::Processed {
                outcome: InitialResponseOutcome::Succeeded,
                ..
            } => {}
            InitialResponse::Processed { outcome, .. } => {
                return Err(io::Error::other(format!(
                    "relay initial response failed: {outcome:?}"
                )));
            }
        }
    }
    Ok(matching.iter().all(|source| {
        matches!(
            source.initial_response(),
            InitialResponse::Processed {
                outcome: InitialResponseOutcome::Succeeded,
                ..
            }
        )
    }))
}

async fn wait_for_ids(
    subscription: &Subscription<Event>,
    relay: &RelayUrl,
    expected: &BTreeSet<EventId>,
) -> Result<Arc<SubscriptionState<Event>>, Box<dyn Error>> {
    let mut live = subscription.live();
    let snapshot = tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = subscription.snapshot();
            if relay_sources_ready(&state, relay)? && matching_ids(&state) == *expected {
                return Ok::<_, io::Error>(state);
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("query observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("query observation exceeded ten seconds"))??;
    Ok(snapshot)
}

fn print_query_state(
    stage: &str,
    state: &SubscriptionState<Event>,
    roles: &[(EventId, &str)],
) -> Result<(), Box<dyn Error>> {
    println!(
        "typed query stage={} accepted_events={}",
        stage,
        state.accepted().values().len()
    );
    for value in state.accepted().values() {
        let event = value.value();
        let role = roles
            .iter()
            .find_map(|(id, role)| (*id == event.id).then_some(*role))
            .unwrap_or("unknown");
        let record = accepted_record(value)?;
        let occurrences = record
            .occurrences()
            .iter()
            .map(|relay| relay.as_str())
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "typed event role={} id={} created_at={} occurrences=[{}]",
            role,
            event.id,
            event.created_at.as_secs(),
            occurrences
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

    let query = Query::only_from([Filter::new().id(event.id).limit(1)], [relay.clone()]);
    let subscription = fava.subscribe(query)?;
    let state = wait_for_ids(&subscription, &relay, &BTreeSet::from([event.id])).await?;
    let value = state
        .accepted()
        .values()
        .first()
        .ok_or_else(|| io::Error::other("fixture event is absent"))?;
    let record = accepted_record(value)?;
    println!(
        "local read relay={} event_id={} source=processed-eose occurrences={}",
        relay,
        event.id,
        record.occurrences().len()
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

    let follows = Query::only_from(
        [Filter::new()
            .kind(Kind::ContactList)
            .author(viewer.public_key())],
        [relay.clone()],
    )
    .flat_map(followed_keys);
    let live_author = Value::new(direct.public_key());
    let notes = Query::only_from([Filter::new().kind(Kind::TextNote)], [relay.clone()]).authors([
        Query::fixed(direct.public_key()),
        Query::live(live_author.live()),
        follows,
    ]);
    let subscription = fava.subscribe(notes)?;
    let roles = [
        (direct_note.id, "direct"),
        (old_note.id, "old-follow"),
        (new_note.id, "new-follow"),
    ];

    let initial = wait_for_ids(
        &subscription,
        &relay,
        &BTreeSet::from([direct_note.id, old_note.id]),
    )
    .await?;
    print_query_state("initial", &initial, &roles)?;

    let new_list = EventBuilder::new(Kind::ContactList, "")
        .tag(Tag::public_key(new_follow.public_key()))
        .custom_created_at(Timestamp::from_secs(base + 1))
        .finalize(&viewer)?;
    publish_owned(fava, &relay, new_list).await?;
    let replaced = wait_for_ids(
        &subscription,
        &relay,
        &BTreeSet::from([direct_note.id, new_note.id]),
    )
    .await?;
    print_query_state("follow-replaced", &replaced, &roles)?;

    live_author.set(old_follow.public_key())?;
    let live_changed = wait_for_ids(
        &subscription,
        &relay,
        &BTreeSet::from([direct_note.id, old_note.id, new_note.id]),
    )
    .await?;
    print_query_state("live-author-changed", &live_changed, &roles)?;
    Ok(())
}

struct RoutingData {
    ordinary_author: PublicKey,
    ordinary_note: Event,
    empty_author: PublicKey,
    empty_note: Event,
    failed_author: PublicKey,
    failed_note: Event,
}

async fn seed_routing_data(
    indexer: &RelayUrl,
    ordinary: &RelayUrl,
    fallback: &RelayUrl,
) -> Result<RoutingData, Box<dyn Error>> {
    let ordinary_author = Keys::generate();
    let empty_author = Keys::generate();
    let failed_author = Keys::generate();
    let base = Timestamp::now().as_secs().saturating_sub(1);
    let ordinary_note = EventBuilder::new(Kind::TextNote, "routing ordinary")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(3)))
        .finalize(&ordinary_author)?;
    let empty_note = EventBuilder::new(Kind::TextNote, "routing empty discovery")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(2)))
        .finalize(&empty_author)?;
    let failed_note = EventBuilder::new(Kind::TextNote, "routing failed discovery")
        .custom_created_at(Timestamp::from_secs(base.saturating_sub(1)))
        .finalize(&failed_author)?;
    let ordinary_url = ordinary.to_string();
    let relay_list = EventBuilder::new(Kind::RelayList, "")
        .tag(Tag::parse(["r", ordinary_url.as_str(), "write"])?)
        .custom_created_at(Timestamp::from_secs(base))
        .finalize(&ordinary_author)?;

    let seeder = assembly()?;
    publish_owned(&seeder, ordinary, ordinary_note.clone()).await?;
    publish_owned(&seeder, indexer, relay_list).await?;
    publish_owned(&seeder, fallback, empty_note.clone()).await?;
    publish_owned(&seeder, fallback, failed_note.clone()).await?;
    seeder.shutdown().await;

    Ok(RoutingData {
        ordinary_author: ordinary_author.public_key(),
        ordinary_note,
        empty_author: empty_author.public_key(),
        empty_note,
        failed_author: failed_author.public_key(),
        failed_note,
    })
}

#[derive(Clone, Copy)]
enum RoutingExpectation {
    Ordinary,
    EmptyResponse,
    FailedDiscovery,
}

impl RoutingExpectation {
    fn name(self) -> &'static str {
        match self {
            Self::Ordinary => "ordinary",
            Self::EmptyResponse => "successful-empty-response",
            Self::FailedDiscovery => "failed-discovery",
        }
    }

    fn outcome(self) -> ContributionOutcome {
        match self {
            Self::Ordinary => ContributionOutcome::Proposed,
            Self::EmptyResponse => ContributionOutcome::NotSeenInResponses,
            Self::FailedDiscovery => ContributionOutcome::Unresolved,
        }
    }
}

fn source_processed_eose(source: &fava_queries::SourceRecord) -> bool {
    matches!(
        source.initial_response(),
        InitialResponse::Processed {
            outcome: InitialResponseOutcome::Succeeded,
            ..
        }
    )
}

fn source_failed_before_eose(source: &fava_queries::SourceRecord) -> bool {
    !source_processed_eose(source)
        && (source.failure().is_some() || source.interruption().is_some())
}

fn route_matches(
    route: &RouteState,
    subscription: &SubscriptionState<Event>,
    expectation: RoutingExpectation,
    selected: Option<&RelayUrl>,
    fallback_relay: &RelayUrl,
    occurrence: &RelayUrl,
    event_id: EventId,
) -> bool {
    if route.failure().is_some()
        || route.routers().len() != 2
        || route.destinations().len() != usize::from(selected.is_some())
        || matches!(expectation, RoutingExpectation::FailedDiscovery) != selected.is_none()
    {
        return false;
    }
    let outbox = &route.routers()[0];
    let fallback = &route.routers()[1];
    if outbox.inputs().len() != 1
        || !fallback.inputs().is_empty()
        || outbox.contribution().mode() != ContributionMode::Ordinary
        || outbox.contribution().outcome() != expectation.outcome()
        || fallback.contribution().mode() != ContributionMode::Fallback
        || fallback.contribution().outcome() != ContributionOutcome::Proposed
        || fallback.contribution().proposals().len() != 1
        || fallback.contribution().proposals()[0].relay() != fallback_relay
        || fallback.contribution().proposals()[0].reason() != DestinationReason::Fallback
    {
        return false;
    }
    if let Some(selected) = selected {
        let (expected_reason, expected_router) = match expectation {
            RoutingExpectation::Ordinary => (DestinationReason::Outbox, outbox.id()),
            RoutingExpectation::EmptyResponse => (DestinationReason::Fallback, fallback.id()),
            RoutingExpectation::FailedDiscovery => return false,
        };
        if route.destinations()[0].relay() != selected
            || route.destinations()[0].reasons() != BTreeSet::from([expected_reason])
            || route.destinations()[0].attributions().len() != 1
            || route.destinations()[0]
                .attributions()
                .iter()
                .next()
                .is_none_or(|attribution| attribution.router() != expected_router)
        {
            return false;
        }
    }
    let input = &outbox.inputs()[0];
    let support_ready = match expectation {
        RoutingExpectation::Ordinary => {
            let Some(selected) = selected else {
                return false;
            };
            route.supporting_work() == SupportingWork::Observed
                && input.sources().iter().any(source_processed_eose)
                && input
                    .associations()
                    .iter()
                    .filter_map(ValueAssociation::accepted_record)
                    .any(|record| record.occurrences() == &BTreeSet::from([occurrence.clone()]))
                && outbox.contribution().proposals().len() == 1
                && outbox.contribution().proposals()[0].relay() == selected
                && outbox.contribution().proposals()[0].reason() == DestinationReason::Outbox
        }
        RoutingExpectation::EmptyResponse => {
            route.supporting_work() == SupportingWork::Observed
                && input.sources().iter().any(source_processed_eose)
                && input.associations().is_empty()
                && outbox.contribution().proposals().is_empty()
        }
        RoutingExpectation::FailedDiscovery => {
            input.sources().iter().any(source_failed_before_eose)
                && input.associations().is_empty()
                && outbox.contribution().proposals().is_empty()
        }
    };
    if !support_ready {
        return false;
    }
    let values = subscription.accepted().values();
    if matches!(expectation, RoutingExpectation::FailedDiscovery) {
        return values.is_empty();
    }
    let Some(selected) = selected else {
        return false;
    };
    values.len() == 1
        && values[0].value().id == event_id
        && accepted_record(&values[0])
            .is_ok_and(|record| record.occurrences() == &BTreeSet::from([selected.clone()]))
}

async fn wait_for_routing_case(
    route: &Route,
    subscription: &Subscription<Event>,
    expectation: RoutingExpectation,
    selected: Option<&RelayUrl>,
    fallback_relay: &RelayUrl,
    support_occurrence: &RelayUrl,
    event_id: EventId,
) -> Result<(Arc<RouteState>, Arc<SubscriptionState<Event>>), Box<dyn Error>> {
    let mut route_live = route.live();
    let mut subscription_live = subscription.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let route_state = route.snapshot();
            let subscription_state = subscription.snapshot();
            if route_matches(
                &route_state,
                &subscription_state,
                expectation,
                selected,
                fallback_relay,
                support_occurrence,
                event_id,
            ) {
                return Ok::<_, io::Error>((route_state, subscription_state));
            }
            tokio::select! {
                changed = route_live.changed() => {
                    changed.map_err(|_| io::Error::other("routing observation closed"))?;
                }
                changed = subscription_live.changed() => {
                    changed.map_err(|_| io::Error::other("routed subscription observation closed"))?;
                }
            }
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{} routing case exceeded ten seconds", expectation.name())))?
    .map_err(Into::into)
}

fn initial_response_name(source: &fava_queries::SourceRecord) -> &'static str {
    if source_failed_before_eose(source) {
        "failed-before-eose"
    } else if source_processed_eose(source) {
        "processed-eose"
    } else if source.is_unfinished() {
        "unfinished"
    } else {
        "not-applicable"
    }
}

fn print_routing_case(
    expectation: RoutingExpectation,
    route: &RouteState,
    subscription: &SubscriptionState<Event>,
    event_role: &str,
) -> Result<(), Box<dyn Error>> {
    for router in route.routers() {
        let contribution = router.contribution();
        if contribution.proposals().is_empty() {
            println!(
                "routing proposal case={} router={} mode={:?} outcome={:?} relay=- reason=-",
                expectation.name(),
                router.id().get(),
                contribution.mode(),
                contribution.outcome()
            );
        }
        for proposal in contribution.proposals() {
            println!(
                "routing proposal case={} router={} mode={:?} outcome={:?} relay={} reason={:?}",
                expectation.name(),
                router.id().get(),
                contribution.mode(),
                contribution.outcome(),
                proposal.relay(),
                proposal.reason()
            );
        }
        for input in router.inputs() {
            for source in input.sources() {
                println!(
                    "routing support case={} router={} query={} revision={} outcome={} failure={} interruption={}",
                    expectation.name(),
                    router.id().get(),
                    input.query().get(),
                    source.revision(),
                    initial_response_name(source),
                    source.failure().is_some(),
                    source.interruption().is_some()
                );
            }
            for association in input.associations() {
                if let Some(record) = association.accepted_record() {
                    let occurrences = record
                        .occurrences()
                        .iter()
                        .map(|relay| relay.as_str())
                        .collect::<Vec<_>>()
                        .join(",");
                    println!(
                        "routing support association case={} router={} query={} occurrences=[{}]",
                        expectation.name(),
                        router.id().get(),
                        input.query().get(),
                        occurrences
                    );
                }
            }
        }
    }
    for destination in route.destinations() {
        let attributions = destination
            .attributions()
            .iter()
            .map(|attribution| format!("{}:{:?}", attribution.router().get(), attribution.reason()))
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "routing selected case={} relay={} reasons={:?} attributions=[{}] supporting_work={:?}",
            expectation.name(),
            destination.relay(),
            destination.reasons(),
            attributions,
            route.supporting_work()
        );
    }
    let Some(value) = subscription.accepted().values().first() else {
        if matches!(expectation, RoutingExpectation::FailedDiscovery) {
            println!(
                "routing event case={} role={} absent=true",
                expectation.name(),
                event_role
            );
            return Ok(());
        }
        return Err(io::Error::other("routed event is absent").into());
    };
    let record = accepted_record(value)?;
    let occurrences = record
        .occurrences()
        .iter()
        .map(|relay| relay.as_str())
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "routing event case={} role={} id={} created_at={} occurrences=[{}]",
        expectation.name(),
        event_role,
        value.value().id,
        value.value().created_at.as_secs(),
        occurrences
    );
    Ok(())
}

struct RoutedReadCase<'a> {
    indexer: RelayUrl,
    fallback: RelayUrl,
    selected: Option<RelayUrl>,
    support_occurrence: RelayUrl,
    author: PublicKey,
    event: &'a Event,
    expectation: RoutingExpectation,
    role: &'static str,
}

async fn routed_read_case(case: RoutedReadCase<'_>) -> Result<(), Box<dyn Error>> {
    let fava = routed_assembly(case.indexer, case.fallback.clone())?;
    let subscription = fava.subscribe(Query::events([Filter::new()
        .kind(Kind::TextNote)
        .author(case.author)]))?;
    let route = subscription
        .snapshot()
        .sources()
        .first()
        .and_then(|source| source.route())
        .ok_or_else(|| io::Error::other("routed source has no retained route"))?;
    let (route_state, subscription_state) = wait_for_routing_case(
        &route,
        &subscription,
        case.expectation,
        case.selected.as_ref(),
        &case.fallback,
        &case.support_occurrence,
        case.event.id,
    )
    .await?;
    print_routing_case(
        case.expectation,
        &route_state,
        &subscription_state,
        case.role,
    )?;
    fava.shutdown().await;
    Ok(())
}

async fn routing_scenarios(
    indexer: RelayUrl,
    ordinary: RelayUrl,
    fallback: RelayUrl,
    failure_indexer: RelayUrl,
) -> Result<(), Box<dyn Error>> {
    let data = seed_routing_data(&indexer, &ordinary, &fallback).await?;
    routed_read_case(RoutedReadCase {
        indexer: indexer.clone(),
        fallback: fallback.clone(),
        selected: Some(ordinary),
        support_occurrence: indexer.clone(),
        author: data.ordinary_author,
        event: &data.ordinary_note,
        expectation: RoutingExpectation::Ordinary,
        role: "ordinary",
    })
    .await?;
    routed_read_case(RoutedReadCase {
        indexer,
        fallback: fallback.clone(),
        selected: Some(fallback.clone()),
        support_occurrence: fallback.clone(),
        author: data.empty_author,
        event: &data.empty_note,
        expectation: RoutingExpectation::EmptyResponse,
        role: "fallback-after-empty-response",
    })
    .await?;
    routed_read_case(RoutedReadCase {
        indexer: failure_indexer,
        fallback: fallback.clone(),
        selected: None,
        support_occurrence: fallback,
        author: data.failed_author,
        event: &data.failed_note,
        expectation: RoutingExpectation::FailedDiscovery,
        role: "blocked-after-failed-discovery",
    })
    .await?;
    Ok(())
}

async fn bounded_relay_read(fava: &App, relay: RelayUrl) -> Result<(), Box<dyn Error>> {
    let since = Timestamp::from_secs(
        Timestamp::now()
            .as_secs()
            .saturating_sub(RELAY_WINDOW_SECONDS),
    );
    let query = Query::only_from(
        [Filter::new()
            .kind(Kind::TextNote)
            .since(since)
            .limit(RELAY_LIMIT)],
        [relay.clone()],
    );
    let subscription = fava.subscribe(query)?;
    let mut live = subscription.live();
    let state = tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = subscription.snapshot();
            if relay_sources_ready(&state, &relay)? {
                return Ok::<_, io::Error>(state);
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("relay subscription observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("relay read exceeded ten seconds"))??;
    let values = state.accepted().values();
    println!(
        "relay read relay={} since={} limit={} source=processed-eose accepted_events={} writes=none",
        relay,
        since.as_secs(),
        RELAY_LIMIT,
        values.len()
    );
    for value in values {
        let record = accepted_record(value)?;
        let occurrences = record
            .occurrences()
            .iter()
            .map(|relay| relay.as_str())
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "public event id={} created_at={} occurrences=[{}]",
            value.value().id,
            value.value().created_at.as_secs(),
            occurrences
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
        bounded_relay_read(&fava, relay).await?;
    }
    fava.shutdown().await;
    drop(fava);
    routing_scenarios(
        options.indexer,
        options.fixture,
        options.fallback,
        options.failure_indexer,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_RELAYS, OPERATION_TIMEOUT, RELAY_LIMIT, RELAY_WINDOW_SECONDS, source_failed_before_eose,
    };
    use fava_queries::{InitialResponse, SourceInterruption, SourceKind, SourceRecord};

    #[test]
    fn network_bounds_are_explicit() {
        assert_eq!(MAX_RELAYS, 3);
        assert_eq!(RELAY_LIMIT, 20);
        assert_eq!(RELAY_WINDOW_SECONDS, 3_600);
        assert_eq!(OPERATION_TIMEOUT.as_secs(), 10);
    }

    #[test]
    fn closure_alone_is_not_failed_discovery() {
        let closed = SourceRecord::new(
            fava_queries::Query::fixed(()).id(),
            1,
            SourceKind::Store,
            InitialResponse::Pending,
            None,
            None,
            true,
        );
        assert!(!source_failed_before_eose(&closed));

        let interrupted = SourceRecord::new(
            fava_queries::Query::fixed(()).id(),
            2,
            SourceKind::Store,
            InitialResponse::Pending,
            Some(SourceInterruption {
                attempt: 1,
                reason: "controlled failure".into(),
            }),
            None,
            true,
        );
        assert!(source_failed_before_eose(&interrupted));
    }
}
