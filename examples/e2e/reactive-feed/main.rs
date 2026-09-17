use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava::{Fava, Item, Match, Request, Scope, Sent, Sources};
use fava_accounts::Accounts;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Events, Source};
use fava_follows::{followed_keys, follows};
use fava_live::Live;
use fava_publications::{MemoryPublicationStore, Publications};
use fava_router_fallback::Fallback;
use fava_routing::Routers;
use fava_simple_groups::{METADATA, SimpleGroup, SimpleGroupState, saved_by, state_of};
use nostr::prelude::{
    Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag, Timestamp,
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
const SAVED_GROUPS: Kind = Kind::Custom(10009);
type App = Fava<MemoryPublicationStore>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);
type GroupSet = BTreeSet<(String, String)>;

struct Fixture {
    discovery: RelayUrl,
    first_group_relay: RelayUrl,
    second_group_relay: RelayUrl,
    first_group_authority: Keys,
    second_group_authority: Keys,
}

impl Fixture {
    fn relays(&self) -> [&RelayUrl; 3] {
        [
            &self.discovery,
            &self.first_group_relay,
            &self.second_group_relay,
        ]
    }

    fn authority(&self, relay: &RelayUrl) -> Option<PublicKey> {
        if relay == &self.first_group_relay {
            Some(self.first_group_authority.public_key())
        } else if relay == &self.second_group_relay {
            Some(self.second_group_authority.public_key())
        } else {
            None
        }
    }
}

/// The live list composition and the current fixed-group state operation.
struct Feed {
    followed: Live<BTreeSet<PublicKey>>,
    saved: Live<BTreeSet<SimpleGroup>>,
    states: Option<Live<Vec<SimpleGroupState>>>,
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
    let path = std::env::temp_dir().join(format!(
        "fava2-reactive-feed-{}-{}.db",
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
        .routers(move |_| Routers::new().with(Fallback::new([discovery]))))
}

async fn publish(fava: &App, relay: &RelayUrl, event: Event) -> Result<(), Box<dyn Error>> {
    let publication = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })?
        .publish(event)?;
    let mut changes = publication.subscribe_changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if let Some(answer) = state.answer(relay) {
                match answer {
                    Sent::Accepted { .. } => return Ok(()),
                    Sent::Refused { message } => {
                        return Err(io::Error::other(format!(
                            "fixture delivery was refused: {message}"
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
    let mut builder = EventBuilder::new(SAVED_GROUPS, "");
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

fn groups(states: &[SimpleGroupState]) -> GroupSet {
    states
        .iter()
        .map(|state| {
            (
                state.group.id.as_str().to_owned(),
                state.group.relay.to_string(),
            )
        })
        .collect()
}

fn saved_group_set(groups: &BTreeSet<SimpleGroup>) -> GroupSet {
    groups
        .iter()
        .map(|group| (group.id.as_str().to_owned(), group.relay.to_string()))
        .collect()
}

fn saved_rows(event: &Event) -> GroupSet {
    event
        .tags
        .iter()
        .map(|tag| tag.as_slice())
        .filter(|row| row.first().is_some_and(|name| name == "group"))
        .filter_map(|row| Some((row.get(1)?.clone(), row.get(2)?.parse::<RelayUrl>().ok()?)))
        .map(|(id, relay)| (id, relay.to_string()))
        .collect()
}

/// A stamp for an edit made now that still beats `previous`.
fn edited_after(previous: u64) -> u64 {
    Timestamp::now().as_secs().max(previous + 1)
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

/// Whether this `Fava` holds an open connection to `relay`. A relay is kept
/// connected only while something made from it is held, so this is the
/// chain's demand on that relay. The probe handle is dropped at once.
fn connected(fava: &App, relay: &RelayUrl) -> bool {
    *fava.relays().relay(relay.clone()).connected().snapshot()
}

fn connections(fava: &App, fixture: &Fixture) -> [bool; 3] {
    fixture.relays().map(|relay| connected(fava, relay))
}

/// What reaches a subscription asking only `relay`, up to its EOSE.
async fn sent_by(
    fava: &App,
    relay: &RelayUrl,
    filter: Filter,
) -> Result<Vec<Arc<Event>>, Box<dyn Error>> {
    let mut subscription = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })?
        .subscribe(Request::new([filter.clone()]))?;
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
                        "{relay} closed the REQ: {message}"
                    )));
                }
                Some(_) => {}
                None => return Err(io::Error::other(format!("{relay} subscription ended"))),
            }
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{relay} sent no EOSE in ten seconds")))??;
    let cached = fava
        .scoped(Scope {
            sources: Sources {
                relays: Some(false),
                ..Default::default()
            },
            ..Default::default()
        })?
        .subscribe(Request::new([filter]))?;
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

/// Checks that the relays sent what the chain shows: the discovery relay
/// sends the selected account's follow list and the followed authors' saved
/// lists, and each group's relay sends the metadata shown for it, signed by
/// the key its NIP-11 document names.
async fn check_provenance(
    fava: &App,
    fixture: &Fixture,
    selected: Option<PublicKey>,
    followed: &BTreeSet<PublicKey>,
    states: &[SimpleGroupState],
) -> Result<(), Box<dyn Error>> {
    let Some(selected) = selected else {
        return Ok(());
    };
    let lists = sent_by(
        fava,
        &fixture.discovery,
        Filter::new().kind(Kind::ContactList).author(selected),
    )
    .await?;
    let newest = lists.iter().max_by_key(|list| list.created_at);
    let sent_follows = newest
        .map(|list| followed_keys(list).into_iter().collect::<BTreeSet<_>>())
        .unwrap_or_default();
    if &sent_follows != followed {
        return Err(io::Error::other(format!(
            "discovery sent follows {sent_follows:?}, the chain follows {followed:?}"
        ))
        .into());
    }
    let mut saved = GroupSet::new();
    if !followed.is_empty() {
        let lists = sent_by(
            fava,
            &fixture.discovery,
            Filter::new()
                .kind(SAVED_GROUPS)
                .authors(followed.iter().copied()),
        )
        .await?;
        for author in followed {
            if let Some(list) = lists
                .iter()
                .filter(|list| list.pubkey == *author)
                .max_by_key(|list| list.created_at)
            {
                saved.extend(saved_rows(list));
            }
        }
    }
    if saved != groups(states) {
        return Err(io::Error::other(format!(
            "discovery sent saved groups {saved:?}, the chain shows {:?}",
            groups(states)
        ))
        .into());
    }
    for state in states {
        let metadata = state.metadata.as_ref().ok_or_else(|| {
            io::Error::other(format!("{} has state but no metadata", state.group.id))
        })?;
        if fixture.authority(&state.group.relay) != Some(metadata.event.pubkey) {
            return Err(io::Error::other(format!(
                "{} metadata is not signed by its relay's NIP-11 key",
                state.group.id
            ))
            .into());
        }
        let sent = sent_by(
            fava,
            &state.group.relay,
            Filter::new().id(metadata.event.id),
        )
        .await?;
        if !sent.iter().any(|event| event.id == metadata.event.id) {
            return Err(io::Error::other(format!(
                "{} did not send the metadata shown for {}",
                state.group.relay, state.group.id
            ))
            .into());
        }
    }
    Ok(())
}

async fn wait_for_level(
    label: &str,
    fava: &App,
    fixture: &Fixture,
    feed: &mut Feed,
    wanted: &GroupSet,
    wanted_connections: [bool; 3],
) -> Result<(), Box<dyn Error>> {
    let mut saved_changes = feed.saved.changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        while saved_group_set(&feed.saved.snapshot()) != *wanted {
            saved_changes
                .changed()
                .await
                .map_err(|_| io::Error::other("saved-group observation closed"))?;
        }
        Ok::<_, io::Error>(())
    })
    .await
    .map_err(|_| io::Error::other(format!("{label} saved groups did not settle")))??;
    drop(feed.states.take());
    feed.states = Some(state_of(fava, feed.saved.snapshot().as_ref().clone())?);
    let states = feed
        .states
        .as_ref()
        .expect("the state operation was just created");

    let mut changes = states.changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            if groups(&states.snapshot()) == *wanted
                && connections(fava, fixture) == wanted_connections
            {
                return;
            }
            // The group states wake this loop; connections are polled.
            tokio::select! {
                _ = changes.changed() => {}
                _ = tokio::time::sleep(Duration::from_millis(25)) => {}
            }
        }
    })
    .await
    .map_err(|_| {
        io::Error::other(format!(
            "{label} did not reach its complete level in ten seconds: groups={:?}, wanted={wanted:?}, connections={:?}, wanted_connections={wanted_connections:?}",
            groups(&states.snapshot()),
            connections(fava, fixture),
        ))
    })?;
    let snapshot = states.snapshot();
    let followed = feed.followed.snapshot();
    let selected = fava.current_account();
    check_provenance(fava, fixture, selected, &followed, &snapshot).await?;
    println!(
        "case={label} revision={} groups={:?} connected={:?} provenance={}",
        states.revision(),
        groups(&snapshot),
        wanted_connections,
        if selected.is_some() {
            "relay-sent"
        } else {
            "none-selected"
        },
    );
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

    // Account, follow, and saved-group composition stays live. Each asserted
    // level explicitly replaces the group-state operation from a saved-list
    // snapshot, making its relay demand fixed for that operation.
    let selected = fava
        .accounts()
        .live()
        .map(|accounts| accounts.current().into_iter().collect::<BTreeSet<_>>());
    let followed = follows(&fava, selected)?;
    let saved = saved_by(&fava, followed.clone())?;
    let mut feed = Feed {
        followed,
        saved,
        states: None,
    };

    wait_for_level(
        "selected-a",
        &fava,
        &fixture,
        &mut feed,
        &expected(&[
            ("photos", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
        ]),
        [true, true, false],
    )
    .await?;

    let followed_both = edited_after(base + 3);
    publish(
        &seeder,
        &fixture.discovery,
        follow_list(
            &viewer_a,
            followed_both,
            &[alice.public_key(), bob.public_key()],
        )?,
    )
    .await?;
    wait_for_level(
        "follow-added",
        &fava,
        &fixture,
        &mut feed,
        &expected(&[
            ("photos", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
            ("photos", &fixture.second_group_relay),
        ]),
        [true, true, true],
    )
    .await?;

    publish(
        &seeder,
        &fixture.discovery,
        saved_groups(
            &alice,
            edited_after(followed_both),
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
        &fixture,
        &mut feed,
        &expected(&[
            ("archive", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
            ("photos", &fixture.second_group_relay),
        ]),
        [true, true, true],
    )
    .await?;

    publish(
        &seeder,
        &fixture.discovery,
        follow_list(&viewer_a, edited_after(followed_both), &[bob.public_key()])?,
    )
    .await?;
    wait_for_level(
        "follow-retracted",
        &fava,
        &fixture,
        &mut feed,
        &expected(&[
            ("common", &fixture.first_group_relay),
            ("photos", &fixture.second_group_relay),
        ]),
        [true, true, true],
    )
    .await?;

    account_result(fava.select_account(viewer_b.public_key()))?;
    wait_for_level(
        "selected-b",
        &fava,
        &fixture,
        &mut feed,
        &expected(&[
            ("archive", &fixture.first_group_relay),
            ("common", &fixture.first_group_relay),
        ]),
        [true, true, false],
    )
    .await?;

    fava.clear_current_account();
    wait_for_level(
        "selected-none",
        &fava,
        &fixture,
        &mut feed,
        &GroupSet::new(),
        [false, false, false],
    )
    .await?;

    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    run().await
}
