use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{EventRecord, Events, RelayUrl};
use fava_follows::{follow, follow_list, unfollow};
use fava_publications::{
    DeliveryState, MaterializationState, MemoryPublicationStore, Publication, Publications,
};
use fava_queries::{Query, QueryValue, ValueAssociation};
use fava_router_fallback::Fallback;
use fava_routing::Routers;
use fava_signer_local::LocalSigner;
use fava_subscriptions::Subscription;
use nostr::prelude::{Event, EventBuilder, EventId, FinalizeEvent, Keys, Kind, Tag, Timestamp};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
type App = Fava<MemoryPublicationStore, MemoryEventStore>;
type AppPublication = Publication<MemoryPublicationStore, MemoryEventStore>;

fn loopback_relay() -> Result<RelayUrl, Box<dyn Error>> {
    let relay: RelayUrl = std::env::var("FAVA_E2E_RELAY_URL")
        .map_err(|_| io::Error::other("FAVA_E2E_RELAY_URL must name an owned fixture"))?
        .parse()?;
    if !relay.as_str().starts_with("ws://127.0.0.1:")
        && !relay.as_str().starts_with("ws://localhost:")
    {
        return Err(io::Error::other("FAVA_E2E_RELAY_URL must be a loopback ws:// URL").into());
    }
    Ok(relay)
}

fn assembly(relay: RelayUrl) -> Result<App, Box<dyn Error>> {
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
        Routers::new().with(Fallback::new([relay])),
    ))
}

fn query_value_record(value: &QueryValue<Event>) -> Result<EventRecord, io::Error> {
    value
        .associations()
        .iter()
        .find_map(ValueAssociation::accepted_record)
        .cloned()
        .ok_or_else(|| io::Error::other("selected follow list has no accepted EventRecord"))
}

async fn wait_for_winner(
    lists: &Subscription<Event>,
    expected: EventId,
) -> Result<EventRecord, Box<dyn Error>> {
    let mut live = lists.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let snapshot = lists.snapshot();
            if let Some(value) = snapshot
                .accepted()
                .values()
                .iter()
                .find(|value| value.value().id == expected)
            {
                if snapshot.accepted().values().len() != 1 {
                    return Err(io::Error::other(
                        "follow-list query selected multiple winners",
                    ));
                }
                return query_value_record(value);
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("follow-list observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("follow-list winner exceeded ten seconds"))?
    .map_err(Into::into)
}

async fn wait_for_acceptance(
    publication: &AppPublication,
    relay: &RelayUrl,
) -> Result<EventId, Box<dyn Error>> {
    let mut changes = publication.subscribe_changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if state.all_destinations_accepted() {
                let event_id = match state.materialization() {
                    MaterializationState::Accepted { event_id } => *event_id,
                    other => {
                        return Err(io::Error::other(format!(
                            "accepted delivery has unexpected materialization: {other:?}"
                        )));
                    }
                };
                let delivery = state
                    .deliveries()
                    .find(|delivery| delivery.relay() == relay)
                    .ok_or_else(|| io::Error::other("fixture delivery is absent"))?;
                if delivery.event_id() != event_id || delivery.state() != DeliveryState::Accepted {
                    return Err(io::Error::other(
                        "delivery does not name the materialized event",
                    ));
                }
                return Ok(event_id);
            }
            if state.is_terminal() {
                return Err(io::Error::other(format!(
                    "fixture publication ended without acceptance: {:?}",
                    state.materialization()
                )));
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other("publication observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("fixture publication exceeded ten seconds"))?
    .map_err(Into::into)
}

async fn publish_signed(
    fava: &App,
    relay: &RelayUrl,
    event: Event,
) -> Result<EventId, Box<dyn Error>> {
    let expected = event.id;
    let publication = fava.to([relay.clone()]).publish(event)?;
    let actual = wait_for_acceptance(&publication, relay).await?;
    if actual != expected {
        return Err(io::Error::other("publication changed a signed event id").into());
    }
    Ok(actual)
}

fn tag_rows(event: &Event) -> Vec<Vec<String>> {
    event
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect()
}

async fn default_timestamp_scenario(relay: RelayUrl) -> Result<(), Box<dyn Error>> {
    let fava = assembly(relay.clone())?;
    let seeder = assembly(relay.clone())?;
    let author = Keys::generate();
    let kept = Keys::generate().public_key();
    let added = Keys::generate().public_key();
    fava.log_in(Arc::new(LocalSigner::new(author.clone())))
        .map_err(|error| io::Error::other(format!("account login failed: {error:?}")))?;

    let base_at = Timestamp::from_secs(Timestamp::now().as_secs().saturating_sub(5));
    let base = EventBuilder::new(Kind::ContactList, "opaque application content")
        .tag(Tag::parse([
            "p",
            kept.to_hex().as_str(),
            "wss://hint.invalid",
        ])?)
        .tag(Tag::parse(["p", "not-a-public-key", "unreadable"])?)
        .tag(Tag::parse(["x-app", "opaque", "keep"])?)
        .tag(Tag::parse(["x-app", "opaque", "keep"])?)
        .custom_created_at(base_at)
        .finalize(&author)?;

    let lists = fava.subscribe(follow_list(Query::fixed(author.public_key())))?;
    publish_signed(&seeder, &relay, base.clone()).await?;
    let selected = wait_for_winner(&lists, base.id).await?;

    let update = follow(&selected, [kept, added]);
    if update.created_at.is_some() {
        return Err(io::Error::other(
            "follow copied the base timestamp instead of using the default",
        )
        .into());
    }
    let expected_rows = vec![
        vec![
            "p".to_owned(),
            kept.to_hex(),
            "wss://hint.invalid".to_owned(),
        ],
        vec![
            "p".to_owned(),
            "not-a-public-key".to_owned(),
            "unreadable".to_owned(),
        ],
        vec!["x-app".to_owned(), "opaque".to_owned(), "keep".to_owned()],
        vec!["x-app".to_owned(), "opaque".to_owned(), "keep".to_owned()],
        vec!["p".to_owned(), added.to_hex()],
    ];
    if update.content != base.content
        || update
            .tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect::<Vec<_>>()
            != expected_rows
    {
        return Err(io::Error::other("follow did not preserve opaque base material").into());
    }

    let publication = fava.to([relay.clone()]).publish(update)?;
    let update_id = wait_for_acceptance(&publication, &relay).await?;
    let winner = wait_for_winner(&lists, update_id).await?;
    let event = winner.event();
    if event.created_at <= base.created_at
        || event.content != base.content
        || tag_rows(event) != expected_rows
    {
        return Err(io::Error::other(
            "default-timestamp update did not become the lossless winner",
        )
        .into());
    }

    println!(
        "default timestamp base_id={} base_created_at={} update_id={} update_created_at={} winner={}",
        base.id,
        base.created_at.as_secs(),
        update_id,
        event.created_at.as_secs(),
        event.id
    );
    fava.shutdown().await;
    seeder.shutdown().await;
    Ok(())
}

async fn competing_replacement_scenario(relay: RelayUrl) -> Result<(), Box<dyn Error>> {
    let fava = assembly(relay.clone())?;
    let competitor = assembly(relay.clone())?;
    let author = Keys::generate();
    let removed = Keys::generate().public_key();
    let competitor_only = Keys::generate().public_key();
    fava.log_in(Arc::new(LocalSigner::new(author.clone())))
        .map_err(|error| io::Error::other(format!("account login failed: {error:?}")))?;

    let base_seconds = Timestamp::now().as_secs().saturating_sub(10);
    let base = EventBuilder::new(Kind::ContactList, "selected base content")
        .tag(Tag::parse([
            "p",
            removed.to_hex().as_str(),
            "wss://base-hint.invalid",
        ])?)
        .tag(Tag::parse(["p", "still-not-a-key", "keep"])?)
        .tag(Tag::parse(["client", "opaque-client-state"])?)
        .custom_created_at(Timestamp::from_secs(base_seconds))
        .finalize(&author)?;

    let lists = fava.subscribe(follow_list(Query::fixed(author.public_key())))?;
    publish_signed(&competitor, &relay, base.clone()).await?;
    let selected = wait_for_winner(&lists, base.id).await?;

    let update_at = Timestamp::from_secs(base_seconds + 1);
    let update = unfollow(&selected, [removed]).custom_created_at(update_at);
    let expected_update_rows = vec![
        vec![
            "p".to_owned(),
            "still-not-a-key".to_owned(),
            "keep".to_owned(),
        ],
        vec!["client".to_owned(), "opaque-client-state".to_owned()],
    ];
    if update.content != base.content
        || update
            .tags
            .iter()
            .map(|tag| tag.as_slice().to_vec())
            .collect::<Vec<_>>()
            != expected_update_rows
    {
        return Err(io::Error::other("unfollow did not preserve opaque base material").into());
    }

    let competitor_event = EventBuilder::new(Kind::ContactList, "competing content")
        .tag(Tag::parse(["p", competitor_only.to_hex().as_str()])?)
        .tag(Tag::parse([
            "competitor",
            "must-not-be-rebased-into-update",
        ])?)
        .custom_created_at(Timestamp::from_secs(base_seconds + 2))
        .finalize(&author)?;
    publish_signed(&competitor, &relay, competitor_event.clone()).await?;
    wait_for_winner(&lists, competitor_event.id).await?;

    let publication = fava.to([relay.clone()]).publish(update)?;
    let update_id = wait_for_acceptance(&publication, &relay).await?;
    let update_record = fava
        .events()
        .current()?
        .record(&update_id)
        .ok_or_else(|| io::Error::other("materialized update is absent from Events"))?;
    if update_record.event().created_at != update_at
        || update_record.event().content != base.content
        || tag_rows(update_record.event()) != expected_update_rows
    {
        return Err(io::Error::other("publication rebased the app's complete update").into());
    }

    let current = lists.snapshot();
    let values = current.accepted().values();
    if values.len() != 1 || values[0].value().id != competitor_event.id {
        return Err(io::Error::other("controlled race reported the wrong actual winner").into());
    }
    let publication_state = publication
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared after acceptance"))?;
    let published_ids = publication_state
        .deliveries()
        .map(|delivery| delivery.event_id())
        .collect::<BTreeSet<_>>();
    if published_ids != BTreeSet::from([update_id]) {
        return Err(io::Error::other("publication changed identity after losing the race").into());
    }

    println!(
        "competing replacement base_id={} update_id={} update_created_at={} competitor_id={} competitor_created_at={} actual_winner={}",
        base.id,
        update_id,
        update_at.as_secs(),
        competitor_event.id,
        competitor_event.created_at.as_secs(),
        values[0].value().id
    );
    fava.shutdown().await;
    competitor.shutdown().await;
    Ok(())
}

async fn run() -> Result<(), Box<dyn Error>> {
    let relay = loopback_relay()?;
    default_timestamp_scenario(relay.clone()).await?;
    competing_replacement_scenario(relay).await
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    run().await
}
