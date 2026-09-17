use std::collections::BTreeSet;
use std::error::Error;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{
    Fava, Item, Match, RelayDocument, RelayStatus, Request, Results, Scope, Sources, Subscription,
};
use fava_accounts::Accounts;
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Events, Source};
use fava_live::{Live, Value};
use fava_publications::{
    MemoryPublicationStore, Publication, PublicationInput, PublicationState, Publications,
};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, Sent,
};
use fava_signer_local::LocalSigner;
use fava_simple_groups::{
    GroupId, GroupUser, METADATA, MetadataEdit, SimpleGroup, SimpleGroupState, apply, create_group,
    edit_metadata, events_in, put_users, saved_by, state_of,
};
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{
    EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, Tag, Timestamp,
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(15);

type App = Fava<MemoryPublicationStore>;
type AppPublication = Publication<MemoryPublicationStore>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    nip29_a: RelayUrl,
    nip29_b: RelayUrl,
    qualification: RelayUrl,
    qualification_host: Keys,
    document_control: String,
}

fn loopback_env(name: &str) -> Result<RelayUrl, Box<dyn Error>> {
    let relay: RelayUrl = std::env::var(name)
        .map_err(|_| io::Error::other(format!("{name} must name an owned local fixture")))?
        .parse()?;
    if !relay.as_str().starts_with("ws://127.0.0.1:")
        && !relay.as_str().starts_with("ws://localhost:")
    {
        return Err(
            io::Error::other(format!("{name} must be a loopback ws:// URL, got {relay}")).into(),
        );
    }
    Ok(relay)
}

impl Fixture {
    fn from_env() -> Result<Self, Box<dyn Error>> {
        let qualification_nsec = std::env::var("FAVA_E2E_NIP11_HOST_NSEC").map_err(|_| {
            io::Error::other("FAVA_E2E_NIP11_HOST_NSEC must be a disposable fixture key")
        })?;
        let fixture = Self {
            nip29_a: loopback_env("FAVA_E2E_NIP29_RELAY_A_URL")?,
            nip29_b: loopback_env("FAVA_E2E_NIP29_RELAY_B_URL")?,
            qualification: loopback_env("FAVA_E2E_NIP11_RELAY_URL")?,
            qualification_host: Keys::parse(&qualification_nsec)?,
            document_control: std::env::var("FAVA_E2E_NIP11_CONTROL_SOCKET").map_err(|_| {
                io::Error::other(
                    "FAVA_E2E_NIP11_CONTROL_SOCKET must name the fixture control socket",
                )
            })?,
        };
        if fixture.nip29_a == fixture.nip29_b
            || fixture.nip29_a == fixture.qualification
            || fixture.nip29_b == fixture.qualification
        {
            return Err(io::Error::other("all three fixture relay URLs must differ").into());
        }
        Ok(fixture)
    }

    fn enable_qualification_self(&self) -> Result<(), Box<dyn Error>> {
        let mut stream = UnixStream::connect(&self.document_control)?;
        stream.set_read_timeout(Some(OPERATION_TIMEOUT))?;
        stream.set_write_timeout(Some(OPERATION_TIMEOUT))?;
        stream.write_all(b"enable-self\n")?;
        stream.flush()?;
        let mut response = String::new();
        BufReader::new(stream).read_line(&mut response)?;
        if response.trim_end() != "self-enabled" {
            return Err(io::Error::other(format!(
                "document fixture returned {:?}, expected self-enabled",
                response.trim_end()
            ))
            .into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct AuthenticationObservations {
    authenticated: Mutex<BTreeSet<RelayUrl>>,
    declined: Mutex<Vec<(RelayUrl, Option<PublicKey>)>>,
}

struct OwnedGroupAuthentication {
    relays: BTreeSet<RelayUrl>,
    account: PublicKey,
    observations: Arc<AuthenticationObservations>,
}

impl AuthenticationPolicy for OwnedGroupAuthentication {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let authenticate = self.relays.contains(&challenge.relay)
            && challenge
                .required_account
                .is_none_or(|required| required == self.account);
        let decision = if authenticate {
            self.observations
                .authenticated
                .lock()
                .expect("authentication observations poisoned")
                .insert(challenge.relay);
            AuthenticationDecision::Authenticate {
                account: self.account,
            }
        } else {
            self.observations
                .declined
                .lock()
                .expect("authentication observations poisoned")
                .push((challenge.relay, challenge.required_account));
            AuthenticationDecision::Decline
        };
        Box::pin(async move { decision })
    }
}

fn assembly(
    accounts: Accounts,
    group_relays: BTreeSet<RelayUrl>,
    account: PublicKey,
    observations: Arc<AuthenticationObservations>,
) -> Result<App, Box<dyn Error>> {
    let path = std::env::temp_dir().join(format!(
        "fava2-simple-groups-{}-{}.db",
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
    Ok(Fava::with_transport_and_authentication(
        accounts,
        events,
        publications,
        Arc::new(WebSocketTransport::new()),
        Arc::new(OwnedGroupAuthentication {
            relays: group_relays,
            account,
            observations,
        }),
    ))
}

fn group(id: String, relay: RelayUrl) -> Result<SimpleGroup, Box<dyn Error>> {
    let id = GroupId::new(id)
        .map_err(|error| io::Error::other(format!("invalid group id: {error:?}")))?;
    Ok(SimpleGroup::new(id, relay))
}

fn groups(groups: &[&SimpleGroup]) -> Live<BTreeSet<SimpleGroup>> {
    Live::fixed(groups.iter().map(|group| (*group).clone()).collect())
}

/// Waits until `live` satisfies `predicate`, rereading it on each wake.
async fn wait_live<T: Send + Sync + 'static>(
    live: &Live<T>,
    description: &str,
    predicate: impl Fn(&T) -> Result<bool, String>,
) -> Result<Arc<T>, Box<dyn Error>> {
    let mut changes = live.changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let value = live.snapshot();
            match predicate(&value) {
                Ok(true) => return Ok(value),
                Ok(false) => {}
                Err(failure) => return Err(io::Error::other(format!("{description}: {failure}"))),
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other(format!("{description}: observation closed")))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded fifteen seconds")))?
    .map_err(Into::into)
}

/// A relay that closed the subscription's REQ, or a failed cache read.
fn results_failure(results: &Results) -> Option<String> {
    results.error.clone().or_else(|| {
        results.relays.iter().find_map(|(relay, reply)| {
            let RelayStatus::Closed(message) = &reply.status else {
                return None;
            };
            Some(format!("{relay} closed the REQ: {message}"))
        })
    })
}

async fn wait_results(
    subscription: &Subscription,
    description: &str,
    predicate: impl Fn(&Results) -> bool,
) -> Result<Arc<Results>, Box<dyn Error>> {
    wait_live(
        &subscription.live(),
        description,
        |results| match results_failure(results) {
            Some(failure) => Err(failure),
            None => Ok(predicate(results)),
        },
    )
    .await
}

async fn wait_states(
    states: &Live<Vec<SimpleGroupState>>,
    description: &str,
    predicate: impl Fn(&[SimpleGroupState]) -> bool,
) -> Result<Arc<Vec<SimpleGroupState>>, Box<dyn Error>> {
    wait_live(states, description, |states| Ok(predicate(states))).await
}

/// What reaches a subscription asking only `relay`, up to its EOSE.
async fn sent_by(
    fava: &App,
    relay: &RelayUrl,
    filter: Filter,
) -> Result<BTreeSet<EventId>, Box<dyn Error>> {
    let mut subscription = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })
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
    .map_err(|_| io::Error::other(format!("{relay} sent no EOSE in fifteen seconds")))??;
    let cached = fava
        .scoped(Scope {
            sources: Sources {
                relays: Some(false),
                ..Default::default()
            },
            ..Default::default()
        })
        .subscribe(Request::new([filter]))?;
    Ok(cached
        .live()
        .snapshot()
        .events
        .values()
        .filter(|event| event.sources().contains(&source))
        .map(Match::id)
        .collect())
}

/// Whether this `Fava` holds an open connection to `relay`. A relay stays
/// connected only while something made from it is held; this probe handle
/// is dropped at once.
fn connected(fava: &App, relay: &RelayUrl) -> bool {
    *fava.relays().relay(relay.clone()).connected().snapshot()
}

async fn wait_connected(
    fava: &App,
    relay: &RelayUrl,
    wanted: bool,
    description: &str,
) -> Result<(), Box<dyn Error>> {
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        while connected(fava, relay) != wanted {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded fifteen seconds")).into())
}

fn delivery_summary(state: &PublicationState) -> String {
    state
        .destinations()
        .map(|relay| format!("{relay}={:?}", state.answer(relay)))
        .collect::<Vec<_>>()
        .join(",")
}

async fn wait_publication(
    publication: &AppPublication,
    expected_relays: &BTreeSet<RelayUrl>,
    description: &str,
) -> Result<EventId, Box<dyn Error>> {
    let mut changes = publication.subscribe_changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication.current().ok_or_else(|| {
                io::Error::other(format!("{description}: publication disappeared"))
            })?;
            let actual = state.destinations().cloned().collect::<BTreeSet<_>>();
            if &actual == expected_relays && state.all_destinations_accepted() {
                return state.event().map(|event| event.id).ok_or_else(|| {
                    io::Error::other(format!(
                        "{description}: accepted publication has no event id"
                    ))
                });
            }
            if state.is_terminal()
                || state
                    .answers()
                    .any(|(_, answer)| matches!(answer, Sent::Refused { .. }))
            {
                return Err(io::Error::other(format!(
                    "{description}: real relay delivery failed: {}",
                    delivery_summary(&state)
                )));
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other(format!("{description}: observation closed")))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded fifteen seconds")))?
    .map_err(Into::into)
}

fn group_input(
    group: &SimpleGroup,
    builder: EventBuilder,
) -> Result<PublicationInput, Box<dyn Error>> {
    apply(group, PublicationInput::from(builder))
        .map_err(|error| io::Error::other(format!("group application failed: {error:?}")).into())
}

async fn publish_to_group(
    fava: &App,
    group: &SimpleGroup,
    builder: EventBuilder,
    description: &str,
) -> Result<EventId, Box<dyn Error>> {
    let publication = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([group.relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })
        .publish(group_input(group, builder)?)?;
    wait_publication(
        &publication,
        &BTreeSet::from([group.relay.clone()]),
        description,
    )
    .await
}

/// Waits until `relay`'s NIP-11 document satisfies `predicate`. Holding the
/// document does not keep the relay connected.
async fn wait_document(
    fava: &App,
    relay: &RelayUrl,
    description: &str,
    predicate: impl Fn(&RelayDocument) -> bool,
) -> Result<RelayDocument, Box<dyn Error>> {
    let document = fava.relays().relay(relay.clone()).nip11();
    let state = wait_live(&document, description, |state| match state {
        None => Ok(false),
        Some(Err(reason)) => Err(reason.clone()),
        Some(Ok(document)) => Ok(predicate(document)),
    })
    .await?;
    match state.as_ref() {
        Some(Ok(document)) => Ok(document.clone()),
        _ => unreachable!("wait_live returns only a matching document"),
    }
}

async fn present_self(fava: &App, relay: &RelayUrl) -> Result<PublicKey, Box<dyn Error>> {
    wait_document(fava, relay, "NIP-11 self", |document| {
        document.self_key.is_some()
    })
    .await?
    .self_key
    .ok_or_else(|| io::Error::other("NIP-11 document has no self").into())
}

fn state_for<'a>(
    states: &'a [SimpleGroupState],
    group: &SimpleGroup,
) -> Result<&'a SimpleGroupState, io::Error> {
    states
        .iter()
        .find(|state| state.group == *group)
        .ok_or_else(|| io::Error::other(format!("{} state disappeared", group.id)))
}

async fn wait_created_group(
    states: &Live<Vec<SimpleGroupState>>,
    group: &SimpleGroup,
) -> Result<(), Box<dyn Error>> {
    wait_states(states, "created group state", |states| {
        states
            .iter()
            .any(|state| state.group == *group && state.metadata.is_some())
    })
    .await?;
    Ok(())
}

async fn management_scenario(
    fava: &App,
    group_a: &SimpleGroup,
    group_b: &SimpleGroup,
    bob: PublicKey,
) -> Result<(Live<Vec<SimpleGroupState>>, Live<Vec<SimpleGroupState>>), Box<dyn Error>> {
    let state_a = state_of(fava, groups(&[group_a]))?;
    let state_b = state_of(fava, groups(&[group_b]))?;

    publish_to_group(fava, group_a, create_group(group_a), "create group A").await?;
    publish_to_group(fava, group_b, create_group(group_b), "create group B").await?;
    wait_created_group(&state_a, group_a).await?;
    wait_created_group(&state_b, group_b).await?;

    publish_to_group(
        fava,
        group_a,
        edit_metadata(
            group_a,
            MetadataEdit {
                name: Some("fava e2e managed group".to_owned()),
                about: Some("changed by a real NIP-29 management event".to_owned()),
                ..MetadataEdit::default()
            },
        ),
        "edit group metadata",
    )
    .await?;
    let metadata = wait_states(&state_a, "metadata management effect", |states| {
        states.iter().any(|state| {
            state.metadata.as_ref().is_some_and(|metadata| {
                metadata.value.name.as_deref() == Some("fava e2e managed group")
            })
        })
    })
    .await?;

    publish_to_group(
        fava,
        group_a,
        put_users(group_a, [GroupUser::new(bob, ["member"])]),
        "put group member",
    )
    .await?;
    let members = wait_states(&state_a, "membership management effect", |states| {
        states.iter().any(|state| {
            state
                .members
                .as_ref()
                .is_some_and(|members| members.value.contains(&bob))
        })
    })
    .await?;

    let host_a = present_self(fava, &group_a.relay).await?;
    let host_b = present_self(fava, &group_b.relay).await?;
    for states in [&metadata, &members] {
        let state = state_for(states, group_a)?;
        let metadata = state
            .metadata
            .as_ref()
            .ok_or_else(|| io::Error::other("group A metadata disappeared"))?;
        assert_eq!(metadata.event.pubkey, host_a);
        // Relay A sent the state event and relay B did not.
        let by_id = Filter::new().id(metadata.event.id);
        assert!(
            sent_by(fava, &group_a.relay, by_id.clone())
                .await?
                .contains(&metadata.event.id)
        );
        assert!(sent_by(fava, &group_b.relay, by_id).await?.is_empty());
    }
    let snapshot_b = state_b.snapshot();
    let value_b = state_for(&snapshot_b, group_b)?;
    assert_eq!(value_b.metadata.as_ref().unwrap().event.pubkey, host_b);

    println!(
        "scenario=management group={} metadata=changed member={} host_self={} result=observed",
        group_a.id, bob, host_a
    );
    Ok((state_a, state_b))
}

async fn multi_group_content_scenario(
    fava: &App,
    group_a: &SimpleGroup,
    group_b: &SimpleGroup,
) -> Result<(), Box<dyn Error>> {
    let filter = Filter::new().kind(Kind::TextNote);
    let content_a = events_in(fava, groups(&[group_a]), filter.clone())?;
    let content_b = events_in(fava, groups(&[group_b]), filter)?;

    let first = group_input(
        group_a,
        EventBuilder::new(Kind::TextNote, "one event for two real groups"),
    )?;
    let input = apply(group_b, first)
        .map_err(|error| io::Error::other(format!("second group application failed: {error:?}")))?;
    let expected_relays = BTreeSet::from([group_a.relay.clone(), group_b.relay.clone()]);
    let publication = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(expected_relays.clone()),
                ..Default::default()
            },
            ..Default::default()
        })
        .publish(input)?;
    let event_id = wait_publication(
        &publication,
        &expected_relays,
        "one-event/two-group publication",
    )
    .await?;

    // The group's relay has answered its REQ, and the one match is the
    // stored, signed event.
    let content_observed = |results: &Results, relay: &RelayUrl| {
        results
            .relays
            .get(relay)
            .is_some_and(|reply| reply.status == RelayStatus::Eosed)
            && results.events.len() == 1
            && results.events.get(&event_id).is_some_and(Match::is_signed)
    };
    let a = wait_results(&content_a, "group A content", |results| {
        content_observed(results, &group_a.relay)
    })
    .await?;
    let b = wait_results(&content_b, "group B content", |results| {
        content_observed(results, &group_b.relay)
    })
    .await?;
    for (results, relay) in [(&a, &group_a.relay), (&b, &group_b.relay)] {
        let event = results.events.get(&event_id).unwrap();
        assert!(
            sent_by(fava, relay, Filter::new().id(event_id))
                .await?
                .contains(&event_id)
        );
        let h = event
            .tags()
            .iter()
            .filter(|tag| tag.as_slice().first().is_some_and(|name| name == "h"))
            .filter_map(|tag| tag.as_slice().get(1))
            .cloned()
            .collect::<BTreeSet<_>>();
        assert_eq!(
            h,
            BTreeSet::from([group_a.id.to_string(), group_b.id.to_string()])
        );
    }
    println!(
        "scenario=multi-group-content event={} groups=[{},{}] deliveries=accepted",
        event_id, group_a.id, group_b.id
    );
    Ok(())
}

fn saved_builder(
    groups: &[&SimpleGroup],
    created_at: Timestamp,
) -> Result<EventBuilder, Box<dyn Error>> {
    let mut builder = EventBuilder::new(Kind::Custom(10009), "").custom_created_at(created_at);
    for group in groups {
        builder = builder.tag(Tag::parse([
            "group",
            group.id.as_str(),
            group.relay.as_str(),
        ])?);
    }
    Ok(builder)
}

async fn saved_groups_scenario(
    fava: &App,
    author: PublicKey,
    group_a: &SimpleGroup,
    group_b: &SimpleGroup,
) -> Result<(), Box<dyn Error>> {
    let saved = saved_by(fava, Live::fixed(BTreeSet::from([author])))?;
    let initial_revision = saved.revision();
    let base = Timestamp::now().as_secs();

    let first = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([group_a.relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })
        .publish(saved_builder(
            &[group_a],
            Timestamp::from_secs(base.saturating_sub(1)),
        )?)?;
    wait_publication(
        &first,
        &BTreeSet::from([group_a.relay.clone()]),
        "first saved-groups winner",
    )
    .await?;
    wait_live(&saved, "first saved-groups projection", |saved| {
        Ok(*saved == BTreeSet::from([group_a.clone()]))
    })
    .await?;
    let first_revision = saved.revision();
    assert!(first_revision > initial_revision);

    let second = fava
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([group_a.relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        })
        .publish(saved_builder(&[group_b], Timestamp::from_secs(base))?)?;
    wait_publication(
        &second,
        &BTreeSet::from([group_a.relay.clone()]),
        "newer saved-groups winner",
    )
    .await?;
    wait_live(&saved, "newer saved-groups projection", |saved| {
        Ok(*saved == BTreeSet::from([group_b.clone()]))
    })
    .await?;
    let second_revision = saved.revision();
    assert!(second_revision > first_revision);
    println!(
        "scenario=reactive-saved-groups author={} before={} after={} same_value_revisions={}>{}>{}",
        author, group_a.id, group_b.id, second_revision, first_revision, initial_revision
    );
    Ok(())
}

async fn qualification_scenario(fava: &App, fixture: &Fixture) -> Result<(), Box<dyn Error>> {
    let group = group(
        format!("qualification-{}", std::process::id()),
        fixture.qualification.clone(),
    )?;
    // The groups the app shows. The app stops showing the group and shows it
    // again below; the same `state_of` value follows.
    let shown = Value::new(BTreeSet::from([group.clone()]));
    let state = state_of(fava, shown.live())?;
    wait_document(
        fava,
        &fixture.qualification,
        "initial qualification NIP-11",
        |document| document.self_key.is_none(),
    )
    .await?;

    let host_event = EventBuilder::new(METADATA, "")
        .tag(Tag::parse(["d", group.id.as_str()])?)
        .tag(Tag::parse(["name", "host-qualified metadata"])?)
        .finalize(&fixture.qualification_host)?;
    let foreign_event = EventBuilder::new(METADATA, "")
        .tag(Tag::parse(["d", group.id.as_str()])?)
        .tag(Tag::parse(["name", "foreign metadata"])?)
        .finalize(&Keys::generate())?;
    let host_id = host_event.id;
    let foreign_id = foreign_event.id;
    for (role, event) in [
        ("host metadata", host_event),
        ("foreign metadata", foreign_event),
    ] {
        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([fixture.qualification.clone()])),
                    ..Default::default()
                },
                ..Default::default()
            })
            .publish(event)?;
        wait_publication(
            &publication,
            &BTreeSet::from([fixture.qualification.clone()]),
            role,
        )
        .await?;
    }

    // The relay sends both events, and each is stored before the REQ yields
    // it. Group state is computed from the cache when read, so an empty state
    // now means both were refused for want of a host key.
    let raw = sent_by(
        fava,
        &fixture.qualification,
        Filter::new().ids([host_id, foreign_id]),
    )
    .await?;
    assert_eq!(raw, BTreeSet::from([host_id, foreign_id]));
    let unqualified = state.level();
    assert!(unqualified.value().is_empty());
    let before_revision = unqualified.revision();

    fixture.enable_qualification_self()?;
    // A relay's document is fetched again when the relay connects anew. The
    // app stops showing the group, which releases the relay's connection, and
    // then shows it again.
    shown.set(BTreeSet::new())?;
    wait_states(&state, "group hidden", <[SimpleGroupState]>::is_empty).await?;
    wait_connected(
        fava,
        &fixture.qualification,
        false,
        "qualification relay release",
    )
    .await?;
    shown.set(BTreeSet::from([group.clone()]))?;
    let qualified = wait_states(&state, "metadata requalification", |states| {
        states.iter().any(|state| {
            state.metadata.as_ref().is_some_and(|metadata| {
                metadata.event.id == host_id
                    && metadata.value.name.as_deref() == Some("host-qualified metadata")
            })
        })
    })
    .await?;
    assert!(state.revision() > before_revision);
    let metadata = state_for(&qualified, &group)?.metadata.as_ref().unwrap();
    assert_eq!(
        metadata.event.pubkey,
        fixture.qualification_host.public_key()
    );
    assert_ne!(metadata.event.id, foreign_id);
    assert!(
        sent_by(fava, &fixture.qualification, Filter::new().id(host_id))
            .await?
            .contains(&host_id)
    );

    let refreshed = wait_document(
        fava,
        &fixture.qualification,
        "refreshed qualification NIP-11",
        |document| document.self_key == Some(fixture.qualification_host.public_key()),
    )
    .await?;
    assert_eq!(refreshed.self_key, Some(metadata.event.pubkey));
    println!(
        "scenario=host-qualification group={} raw_events=2 typed_events=1 foreign_rejected={} refreshed_self={} same_value_revisions={}>{}",
        group.id,
        foreign_id,
        metadata.event.pubkey,
        state.revision(),
        before_revision
    );
    Ok(())
}

async fn run() -> Result<(), Box<dyn Error>> {
    let fixture = Fixture::from_env()?;
    let admin_keys = Keys::generate();
    let accounts = Accounts::new();
    let admin = accounts
        .add_signer(Arc::new(LocalSigner::new(admin_keys)))
        .map_err(|error| io::Error::other(format!("signer registration failed: {error:?}")))?;
    accounts
        .select_account(admin)
        .map_err(|error| io::Error::other(format!("account selection failed: {error:?}")))?;
    let group_relays = BTreeSet::from([fixture.nip29_a.clone(), fixture.nip29_b.clone()]);
    let authentication = Arc::new(AuthenticationObservations::default());
    let fava = assembly(
        accounts,
        group_relays.clone(),
        admin,
        Arc::clone(&authentication),
    )?;
    let bob = Keys::generate().public_key();
    let suffix = format!("{}-{}", std::process::id(), Timestamp::now().as_secs());
    let group_a = group(format!("fava-a-{suffix}"), fixture.nip29_a.clone())?;
    let group_b = group(format!("fava-b-{suffix}"), fixture.nip29_b.clone())?;

    let (_state_a, _state_b) = management_scenario(&fava, &group_a, &group_b, bob).await?;
    multi_group_content_scenario(&fava, &group_a, &group_b).await?;
    saved_groups_scenario(&fava, admin, &group_a, &group_b).await?;
    qualification_scenario(&fava, &fixture).await?;

    let authenticated = authentication
        .authenticated
        .lock()
        .expect("authentication observations poisoned")
        .clone();
    let declined = authentication
        .declined
        .lock()
        .expect("authentication observations poisoned")
        .clone();
    if authenticated != group_relays || !declined.is_empty() {
        return Err(io::Error::other(format!(
            "owned group AUTH mismatch: authenticated={authenticated:?} declined={declined:?}"
        ))
        .into());
    }
    println!(
        "scenario=owned-group-auth account={} relays=2 result=authenticated",
        admin
    );
    println!(
        "result=passed management=real multi_group_event=accepted saved_groups=reactive qualification=refreshed auth=account-scoped"
    );
    fava.shutdown().await;
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    run().await
}
