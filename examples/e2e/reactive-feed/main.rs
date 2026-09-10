use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_follows::followed_by;
use fava_publications::{DeliveryState, MemoryPublicationStore, Publications};
use fava_queries::{InitialResponse, InitialResponseOutcome, Query, SourceKind};
use fava_router_fallback::Fallback;
use fava_routing::Routers;
use fava_simple_groups::{METADATA, SimpleGroupState, saved_by, state_of};
use fava_subscriptions::{Subscription, SubscriptionState};
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
type App = Fava<MemoryPublicationStore, MemoryEventStore>;
type GroupSet = BTreeSet<(String, String)>;

struct Fixture {
    discovery: RelayUrl,
    first_group_relay: RelayUrl,
    second_group_relay: RelayUrl,
    first_group_authority: Keys,
    second_group_authority: Keys,
}

fn loopback_url(name: &str) -> Result<RelayUrl, Box<dyn Error>> {
    let value = std::env::var(name)
        .map_err(|_| io::Error::other(format!("{name} must name an owned fixture")))?;
    let relay: RelayUrl = value.parse()?;
    if !relay.as_str().starts_with("ws://127.0.0.1:")
        && !relay.as_str().starts_with("ws://localhost:")
    {
        return Err(io::Error::other(format!("{name} must be a loopback ws:// URL")).into());
    }
    Ok(relay)
}

fn authority(name: &str) -> Result<Keys, Box<dyn Error>> {
    let value = std::env::var(name).map_err(|_| {
        io::Error::other(format!(
            "{name} must contain the disposable secret for the matching relay NIP-11 self key"
        ))
    })?;
    Ok(Keys::parse(&value)?)
}

fn fixture() -> Result<Fixture, Box<dyn Error>> {
    Ok(Fixture {
        discovery: loopback_url("FAVA_E2E_RELAY_URL")?,
        first_group_relay: loopback_url("FAVA_E2E_INDEXER_URL")?,
        second_group_relay: loopback_url("FAVA_E2E_FALLBACK_URL")?,
        first_group_authority: authority("FAVA_E2E_INDEXER_SECRET_KEY")?,
        second_group_authority: authority("FAVA_E2E_FALLBACK_SECRET_KEY")?,
    })
}

fn assembly(discovery: RelayUrl) -> Result<App, Box<dyn Error>> {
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
        Routers::new().with(Fallback::new([discovery])),
    ))
}

async fn publish(fava: &App, relay: &RelayUrl, event: Event) -> Result<(), Box<dyn Error>> {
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

fn follow_list(keys: &Keys, at: u64, follows: &[PublicKey]) -> Result<Event, Box<dyn Error>> {
    let builder = follows
        .iter()
        .copied()
        .fold(EventBuilder::new(Kind::ContactList, ""), |builder, key| {
            builder.tag(Tag::public_key(key))
        });
    Ok(builder
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(keys)?)
}

fn saved_groups(
    keys: &Keys,
    at: u64,
    groups: &[(&str, &RelayUrl)],
) -> Result<Event, Box<dyn Error>> {
    let mut builder = EventBuilder::new(Kind::Custom(10009), "");
    for (id, relay) in groups {
        builder = builder.tag(Tag::parse(["group", *id, relay.as_str()])?);
    }
    Ok(builder
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(keys)?)
}

fn metadata(authority: &Keys, at: u64, id: &str, name: &str) -> Result<Event, Box<dyn Error>> {
    Ok(EventBuilder::new(METADATA, "")
        .tag(Tag::parse(["d", id])?)
        .tag(Tag::parse(["name", name])?)
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(authority)?)
}

fn groups(state: &SubscriptionState<SimpleGroupState>) -> GroupSet {
    state
        .accepted()
        .values()
        .iter()
        .map(|value| {
            let group = &value.value().group;
            (group.id.as_str().to_owned(), group.relay.to_string())
        })
        .collect()
}

fn expected(entries: &[(&str, &RelayUrl)]) -> GroupSet {
    entries
        .iter()
        .map(|(id, relay)| ((*id).to_owned(), relay.to_string()))
        .collect()
}

fn account_result<T>(result: Result<T, fava_accounts::AccountError>) -> io::Result<T> {
    result.map_err(|error| io::Error::other(format!("account operation failed: {error:?}")))
}

fn relay_demand(fava: &App, relay: &RelayUrl) -> usize {
    fava.subscriptions()
        .read_demand()
        .iter()
        .filter(|demand| &demand.relay == relay)
        .count()
}

fn relay_sources_complete(
    state: &SubscriptionState<SimpleGroupState>,
    relays: [&RelayUrl; 3],
    wanted: (usize, usize, usize),
) -> bool {
    relays
        .into_iter()
        .zip([wanted.0, wanted.1, wanted.2])
        .all(|(relay, count)| {
            let sources = state
                .accepted()
                .sources()
                .iter()
                .filter(|source| {
                    matches!(source.kind(), SourceKind::Relay { relay: source_relay } if source_relay == relay)
                })
                .collect::<Vec<_>>();
            sources.len() == count
                && sources.iter().all(|source| {
                    source.failure().is_none()
                        && source.interruption().is_none()
                        && !source.is_closed()
                        && matches!(
                            source.initial_response(),
                            InitialResponse::Processed {
                                accepted_events,
                                outcome: InitialResponseOutcome::Succeeded,
                                ..
                            } if *accepted_events > 0
                        )
                })
        })
}

fn values_were_replayed(state: &SubscriptionState<SimpleGroupState>, discovery: &RelayUrl) -> bool {
    state.accepted().values().iter().all(|value| {
        let associations = value
            .associations()
            .iter()
            .filter_map(|association| association.accepted_record())
            .collect::<Vec<_>>();
        let replayed = |kind| {
            associations.iter().any(|record| {
                record.event().kind == kind && record.occurrences().contains(discovery)
            })
        };
        replayed(Kind::Custom(10009))
            && value.value().metadata.as_ref().is_some_and(|metadata| {
                metadata
                    .record
                    .occurrences()
                    .contains(&value.value().group.relay)
            })
    })
}

async fn wait_for_level(
    label: &str,
    fava: &App,
    subscription: &Subscription<SimpleGroupState>,
    wanted: &GroupSet,
    relays: [&RelayUrl; 3],
    wanted_demand: (usize, usize, usize),
) -> Result<(), Box<dyn Error>> {
    let mut live = subscription.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = subscription.snapshot();
            let actual = groups(&state);
            let demands = (
                relay_demand(fava, relays[0]),
                relay_demand(fava, relays[1]),
                relay_demand(fava, relays[2]),
            );
            let sources_complete = relay_sources_complete(&state, relays, wanted_demand);
            let replayed = values_were_replayed(&state, relays[0]);
            if actual == *wanted
                && demands == wanted_demand
                && sources_complete
                && replayed
            {
                println!(
                    "case={label} subscription_revision={} groups={:?} demand={:?} sources=processed-eose replayed=true",
                    state.revision().get(),
                    actual,
                    demands
                );
                return Ok::<(), io::Error>(());
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("reactive feed closed"))?;
        }
    })
    .await
    .map_err(|_| {
        let state = subscription.snapshot();
        io::Error::other(format!(
            "{label} did not reach its complete level in ten seconds: groups={:?}, wanted={wanted:?}, demand={:?}, wanted_demand={wanted_demand:?}, sources_complete={}, replayed={}, sources={:?}",
            groups(&state),
            (relay_demand(fava, relays[0]), relay_demand(fava, relays[1]), relay_demand(fava, relays[2])),
            relay_sources_complete(&state, relays, wanted_demand),
            values_were_replayed(&state, relays[0]),
            state.accepted().sources(),
        ))
    })??;
    Ok(())
}

async fn run() -> Result<(), Box<dyn Error>> {
    let fixture = fixture()?;
    let fava = assembly(fixture.discovery.clone())?;
    let seeder = assembly(fixture.discovery.clone())?;
    let viewer_a = Keys::generate();
    let viewer_b = Keys::generate();
    let alice = Keys::generate();
    let bob = Keys::generate();
    let base = Timestamp::now().as_secs().saturating_sub(30);

    account_result(fava.add_account(viewer_a.public_key()))?;
    account_result(fava.add_account(viewer_b.public_key()))?;
    account_result(fava.select_account(viewer_a.public_key()))?;

    for (relay, event) in [
        (
            &fixture.first_group_relay,
            metadata(&fixture.first_group_authority, base, "photos", "photos one")?,
        ),
        (
            &fixture.first_group_relay,
            metadata(&fixture.first_group_authority, base + 1, "common", "common")?,
        ),
        (
            &fixture.first_group_relay,
            metadata(
                &fixture.first_group_authority,
                base + 2,
                "archive",
                "archive",
            )?,
        ),
        (
            &fixture.second_group_relay,
            metadata(
                &fixture.second_group_authority,
                base,
                "photos",
                "photos two",
            )?,
        ),
    ] {
        publish(&seeder, relay, event).await?;
    }

    publish(
        &seeder,
        &fixture.discovery,
        saved_groups(
            &alice,
            base + 3,
            &[
                ("photos", &fixture.first_group_relay),
                ("common", &fixture.first_group_relay),
            ],
        )?,
    )
    .await?;
    publish(
        &seeder,
        &fixture.discovery,
        saved_groups(
            &bob,
            base + 3,
            &[
                ("photos", &fixture.second_group_relay),
                ("common", &fixture.first_group_relay),
            ],
        )?,
    )
    .await?;
    publish(
        &seeder,
        &fixture.discovery,
        follow_list(&viewer_a, base + 3, &[alice.public_key()])?,
    )
    .await?;
    publish(
        &seeder,
        &fixture.discovery,
        follow_list(&viewer_b, base + 3, &[alice.public_key()])?,
    )
    .await?;

    let accounts = fava.accounts();
    let selected = Query::live(accounts.live()).filter_map(|snapshot| snapshot.current());
    let query = state_of(saved_by(followed_by(selected)));
    let subscription = fava.subscribe(query)?;

    wait_for_level(
        "selected-a",
        &fava,
        &subscription,
        &expected(&[
            ("photos", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
        ]),
        [
            &fixture.discovery,
            &fixture.first_group_relay,
            &fixture.second_group_relay,
        ],
        (2, 2, 0),
    )
    .await?;

    publish(
        &seeder,
        &fixture.discovery,
        follow_list(&viewer_a, base + 4, &[alice.public_key(), bob.public_key()])?,
    )
    .await?;
    wait_for_level(
        "follow-added",
        &fava,
        &subscription,
        &expected(&[
            ("photos", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
            ("photos", &fixture.second_group_relay),
        ]),
        [
            &fixture.discovery,
            &fixture.first_group_relay,
            &fixture.second_group_relay,
        ],
        // One follow-list demand plus one saved-list author fragment each for
        // Alice and Bob. These are logical demands, not WebSocket/REQ counts.
        (3, 2, 1),
    )
    .await?;

    publish(
        &seeder,
        &fixture.discovery,
        saved_groups(
            &alice,
            base + 5,
            &[
                ("archive", &fixture.first_group_relay),
                ("common", &fixture.first_group_relay),
            ],
        )?,
    )
    .await?;
    wait_for_level(
        "saved-groups-replaced",
        &fava,
        &subscription,
        &expected(&[
            ("archive", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
            ("photos", &fixture.second_group_relay),
        ]),
        [
            &fixture.discovery,
            &fixture.first_group_relay,
            &fixture.second_group_relay,
        ],
        (3, 2, 1),
    )
    .await?;

    publish(
        &seeder,
        &fixture.discovery,
        follow_list(&viewer_a, base + 6, &[bob.public_key()])?,
    )
    .await?;
    wait_for_level(
        "follow-retracted",
        &fava,
        &subscription,
        &expected(&[
            ("common", &fixture.first_group_relay),
            ("photos", &fixture.second_group_relay),
        ]),
        [
            &fixture.discovery,
            &fixture.first_group_relay,
            &fixture.second_group_relay,
        ],
        (2, 1, 1),
    )
    .await?;

    account_result(fava.select_account(viewer_b.public_key()))?;
    wait_for_level(
        "selected-b",
        &fava,
        &subscription,
        &expected(&[
            ("archive", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
        ]),
        [
            &fixture.discovery,
            &fixture.first_group_relay,
            &fixture.second_group_relay,
        ],
        (2, 2, 0),
    )
    .await?;

    fava.clear_current_account();
    wait_for_level(
        "selected-none",
        &fava,
        &subscription,
        &GroupSet::new(),
        [
            &fixture.discovery,
            &fixture.first_group_relay,
            &fixture.second_group_relay,
        ],
        (0, 0, 0),
    )
    .await?;

    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    run().await
}
