use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava::{Fava, Match, Scope, Sources, Subscription};
use fava_accounts::Accounts;
use fava_event_model::EventRecord;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::Events;
use fava_follows::{follow, follow_lists, unfollow};
use fava_live::Live;
use fava_publications::{MemoryPublicationStore, Publication, Publications};
use fava_router_fallback::Fallback;
use fava_routing::Routers;
use fava_signer_local::LocalSigner;
use nostr::prelude::{
    Event, EventBuilder, EventId, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag, Timestamp,
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
type App = Fava<MemoryPublicationStore>;
type AppPublication = Publication<MemoryPublicationStore>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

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
    let path = std::env::temp_dir().join(format!(
        "fava2-replaceable-update-{}-{}.db",
        std::process::id(),
        NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    let store: SqliteEventStore = SqliteEventStore::create(path, Default::default())?;
    let events = Events::new(store);
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    Ok(Fava::new(accounts, events, publications)
        .routers(move |_| Routers::new().with(Fallback::new([relay]))))
}

fn follow_list(fava: &App, author: PublicKey) -> Result<Subscription, Box<dyn Error>> {
    Ok(follow_lists(fava, Live::fixed(BTreeSet::from([author])))?)
}

/// Waits until `expected` is the one follow list shown, signed and stored.
async fn wait_for_winner(
    lists: &Subscription,
    expected: EventId,
) -> Result<EventRecord, Box<dyn Error>> {
    let mut live = lists.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let results = live.snapshot();
            if let Some(Match::Signed(event)) = results.events.get(&expected) {
                if results.events.len() != 1 {
                    return Err(io::Error::other(
                        "follow-list subscription showed multiple winners",
                    ));
                }
                return Ok(event.clone());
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
                let event_id = state
                    .event()
                    .map(|event| event.id)
                    .ok_or_else(|| io::Error::other("accepted delivery has no event"))?;
                if !matches!(state.answer(relay), Some(fava::Sent::Accepted { .. })) {
                    return Err(io::Error::other(
                        "delivery does not name the materialized event",
                    ));
                }
                return Ok(event_id);
            }
            if state.is_terminal() {
                return Err(io::Error::other(format!(
                    "fixture publication ended without acceptance: {:?}",
                    state.error()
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
    let publication = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })?
        .publish(event)?;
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

    let lists = follow_list(&fava, author.public_key())?;
    publish_signed(&seeder, &relay, base.clone()).await?;
    let selected = Match::Signed(wait_for_winner(&lists, base.id).await?);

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

    let publication = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })?
        .publish(update)?;
    let update_id = wait_for_acceptance(&publication, &relay).await?;
    let record = wait_for_winner(&lists, update_id).await?;
    let event = record.event();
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

    let lists = follow_list(&fava, author.public_key())?;
    publish_signed(&competitor, &relay, base.clone()).await?;
    let selected = Match::Signed(wait_for_winner(&lists, base.id).await?);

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

    let publication = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })?
        .publish(update)?;
    let update_id = wait_for_acceptance(&publication, &relay).await?;
    let publication_state = publication
        .current()
        .ok_or_else(|| io::Error::other("publication disappeared after acceptance"))?;
    let update_event = publication_state
        .event()
        .ok_or_else(|| io::Error::other("materialized publication has no event"))?;
    if update_event.created_at != update_at
        || update_event.content != base.content
        || tag_rows(update_event) != expected_update_rows
    {
        return Err(io::Error::other("publication rebased the app's complete update").into());
    }

    let current = lists.live().snapshot();
    let winners = current.events.keys().copied().collect::<Vec<_>>();
    if winners != [competitor_event.id] || !current.events[&competitor_event.id].is_signed() {
        return Err(io::Error::other("controlled race reported the wrong actual winner").into());
    }
    if publication_state.event().map(|event| event.id) != Some(update_id) {
        return Err(io::Error::other("publication changed identity after losing the race").into());
    }

    println!(
        "competing replacement base_id={} update_id={} update_created_at={} competitor_id={} competitor_created_at={} actual_winner={}",
        base.id,
        update_id,
        update_at.as_secs(),
        competitor_event.id,
        competitor_event.created_at.as_secs(),
        winners[0]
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
