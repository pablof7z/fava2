use std::collections::BTreeSet;
use std::error::Error;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::Fava;
use fava_accounts::Accounts;
use fava_event_store_memory::MemoryEventStore;
use fava_events::{EventRecord, Events, RelayUrl};
use fava_publications::{
    DeliveryState, MemoryPublicationStore, Publication, PublicationInput, PublicationState,
    Publications,
};
use fava_queries::{InitialResponse, InitialResponseOutcome, Query, QueryValue, SourceKind};
use fava_relays::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, RelayDocumentRead, RelayDocumentState,
};
use fava_signer_local::LocalSigner;
use fava_simple_groups::{
    GroupId, GroupUser, METADATA, MetadataEdit, SimpleGroup, SimpleGroupState, apply, create_group,
    edit_metadata, events_in, put_users, saved_by, state_of,
};
use fava_subscriptions::{Subscription, SubscriptionState};
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp,
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(15);

type App = Fava<MemoryPublicationStore, MemoryEventStore>;
type AppPublication = Publication<MemoryPublicationStore, MemoryEventStore>;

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
    let events = Events::new(MemoryEventStore::new())?;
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

fn accepted_record(value: &QueryValue<Event>) -> Result<&EventRecord, io::Error> {
    value
        .associations()
        .iter()
        .find_map(|association| association.accepted_record())
        .ok_or_else(|| io::Error::other("accepted event has no factual record association"))
}

fn source_failure<T>(state: &SubscriptionState<T>) -> Option<String> {
    state.accepted().sources().iter().find_map(|source| {
        source
            .failure()
            .map(|failure| format!("{failure:?}"))
            .or_else(|| {
                source
                    .interruption()
                    .map(|interruption| interruption.reason.clone())
            })
            .or_else(|| {
                (source.is_closed() && source.is_unfinished())
                    .then(|| "source closed before its initial response".to_owned())
            })
            .or_else(|| match source.initial_response() {
                InitialResponse::Processed { outcome, .. }
                    if *outcome != InitialResponseOutcome::Succeeded =>
                {
                    Some(format!("initial response ended as {outcome:?}"))
                }
                _ => None,
            })
    })
}

async fn wait_subscription<T>(
    subscription: &Subscription<T>,
    description: &str,
    predicate: impl Fn(&SubscriptionState<T>) -> bool,
) -> Result<Arc<SubscriptionState<T>>, Box<dyn Error>> {
    let mut live = subscription.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = subscription.snapshot();
            if let Some(failure) = source_failure(&state) {
                return Err(io::Error::other(format!("{description}: {failure}")));
            }
            if predicate(&state) {
                return Ok(state);
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other(format!("{description}: subscription closed")))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded fifteen seconds")))?
    .map_err(Into::into)
}

fn relay_initial_response_complete<T>(state: &SubscriptionState<T>, relay: &RelayUrl) -> bool {
    let sources = state
        .accepted()
        .sources()
        .iter()
        .filter(|source| {
            matches!(source.kind(), SourceKind::Relay { relay: source_relay } if source_relay == relay)
        })
        .collect::<Vec<_>>();
    !sources.is_empty()
        && sources.iter().all(|source| {
            matches!(
                source.initial_response(),
                InitialResponse::Processed {
                    outcome: InitialResponseOutcome::Succeeded,
                    ..
                }
            )
        })
}

fn document_source_ready<T>(state: &SubscriptionState<T>, relay: &RelayUrl) -> bool {
    state.accepted().sources().iter().any(|source| {
        matches!(source.kind(), SourceKind::Document { relay: source_relay } if source_relay == relay)
            && matches!(source.initial_response(), InitialResponse::NotApplicable)
            && source.failure().is_none()
    })
}

async fn wait_event_ids(
    subscription: &Subscription<Event>,
    relay: &RelayUrl,
    expected: BTreeSet<EventId>,
    description: &str,
) -> Result<Arc<SubscriptionState<Event>>, Box<dyn Error>> {
    wait_subscription(subscription, description, |state| {
        relay_initial_response_complete(state, relay)
            && state
                .accepted()
                .values()
                .iter()
                .map(|value| value.value().id)
                .collect::<BTreeSet<_>>()
                == expected
    })
    .await
}

fn delivery_summary(state: &PublicationState) -> String {
    state
        .deliveries()
        .map(|delivery| format!("{}={:?}", delivery.relay(), delivery.state()))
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
            let actual = state
                .deliveries()
                .map(|delivery| delivery.relay().clone())
                .collect::<BTreeSet<_>>();
            if &actual == expected_relays && state.all_destinations_accepted() {
                return state.materialization().event_id().ok_or_else(|| {
                    io::Error::other(format!(
                        "{description}: accepted publication has no event id"
                    ))
                });
            }
            if state.is_terminal()
                || state.deliveries().any(|delivery| {
                    matches!(
                        delivery.state(),
                        DeliveryState::Refused | DeliveryState::Stopped
                    )
                })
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
    let publication = fava.publish(group_input(group, builder)?)?;
    wait_publication(
        &publication,
        &BTreeSet::from([group.relay.clone()]),
        description,
    )
    .await
}

async fn wait_document(
    document: &RelayDocumentRead,
    description: &str,
    predicate: impl Fn(&RelayDocumentState) -> bool,
) -> Result<Arc<RelayDocumentState>, Box<dyn Error>> {
    let mut live = document.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = document.snapshot();
            match state.as_ref() {
                RelayDocumentState::Failed { reason } => {
                    return Err(io::Error::other(format!("{description}: {reason}")));
                }
                _ if predicate(&state) => return Ok(state),
                _ => {}
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other(format!("{description}: observation closed")))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded fifteen seconds")))?
    .map_err(Into::into)
}

async fn present_self(fava: &App, relay: &RelayUrl) -> Result<PublicKey, Box<dyn Error>> {
    let document = fava.relay_document(relay.clone());
    let state = wait_document(&document, "NIP-11 self", |state| {
        matches!(state, RelayDocumentState::Present(document) if document.self_key.is_some())
    })
    .await?;
    match state.as_ref() {
        RelayDocumentState::Present(document) => Ok(document
            .self_key
            .ok_or_else(|| io::Error::other("NIP-11 document has no self"))?),
        _ => unreachable!(),
    }
}

fn states(state: &SubscriptionState<SimpleGroupState>) -> impl Iterator<Item = &SimpleGroupState> {
    state.accepted().values().iter().map(|value| value.value())
}

async fn wait_created_group(
    state: &Subscription<SimpleGroupState>,
    group: &SimpleGroup,
) -> Result<(), Box<dyn Error>> {
    wait_subscription(state, "created group state", |snapshot| {
        states(snapshot).any(|value| value.group == *group && value.metadata.is_some())
    })
    .await?;
    Ok(())
}

async fn management_scenario(
    fava: &App,
    group_a: &SimpleGroup,
    group_b: &SimpleGroup,
    bob: PublicKey,
) -> Result<
    (
        Subscription<SimpleGroupState>,
        Subscription<SimpleGroupState>,
    ),
    Box<dyn Error>,
> {
    let state_a = fava.subscribe(state_of(Query::fixed(group_a.clone())))?;
    let state_b = fava.subscribe(state_of(Query::fixed(group_b.clone())))?;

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
    let metadata = wait_subscription(&state_a, "metadata management effect", |snapshot| {
        states(snapshot).any(|value| {
            value.metadata.as_ref().is_some_and(|metadata| {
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
    let members = wait_subscription(&state_a, "membership management effect", |snapshot| {
        states(snapshot).any(|value| {
            value
                .members
                .as_ref()
                .is_some_and(|members| members.value.contains(&bob))
        })
    })
    .await?;

    let host_a = present_self(fava, &group_a.relay).await?;
    let host_b = present_self(fava, &group_b.relay).await?;
    for (snapshot, host) in [(&metadata, host_a), (&members, host_a)] {
        let value = states(snapshot)
            .find(|value| value.group == *group_a)
            .ok_or_else(|| io::Error::other("group A state disappeared"))?;
        let record = value
            .metadata
            .as_ref()
            .ok_or_else(|| io::Error::other("group A metadata disappeared"))?;
        assert_eq!(record.record.event().pubkey, host);
        assert_eq!(
            record.record.occurrences(),
            &BTreeSet::from([group_a.relay.clone()])
        );
    }
    let snapshot_b = state_b.snapshot();
    let value_b = states(&snapshot_b)
        .find(|value| value.group == *group_b)
        .ok_or_else(|| io::Error::other("group B state disappeared"))?;
    assert_eq!(
        value_b.metadata.as_ref().unwrap().record.event().pubkey,
        host_b
    );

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
    let content_a = fava.subscribe(events_in(Query::fixed(group_a.clone()), filter.clone()))?;
    let content_b = fava.subscribe(events_in(Query::fixed(group_b.clone()), filter))?;

    let first = group_input(
        group_a,
        EventBuilder::new(Kind::TextNote, "one event for two real groups"),
    )?;
    let input = apply(group_b, first)
        .map_err(|error| io::Error::other(format!("second group application failed: {error:?}")))?;
    let publication = fava.publish(input)?;
    let expected_relays = BTreeSet::from([group_a.relay.clone(), group_b.relay.clone()]);
    let event_id = wait_publication(
        &publication,
        &expected_relays,
        "one-event/two-group publication",
    )
    .await?;

    let content_observed = |state: &SubscriptionState<Event>, relay: &RelayUrl| {
        relay_initial_response_complete(state, relay)
            && state.accepted().values().len() == 1
            && state.accepted().values()[0].value().id == event_id
            && accepted_record(&state.accepted().values()[0])
                .is_ok_and(|record| record.occurrences().contains(relay))
    };
    let a = wait_subscription(&content_a, "group A content", |state| {
        content_observed(state, &group_a.relay)
    })
    .await?;
    let b = wait_subscription(&content_b, "group B content", |state| {
        content_observed(state, &group_b.relay)
    })
    .await?;
    for (snapshot, relay) in [(&a, &group_a.relay), (&b, &group_b.relay)] {
        let value = snapshot.accepted().values().first().unwrap();
        assert_eq!(value.value().id, event_id);
        assert!(accepted_record(value)?.occurrences().contains(relay));
        let h = value
            .value()
            .tags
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

fn saved_values(state: &SubscriptionState<SimpleGroup>) -> BTreeSet<SimpleGroup> {
    state
        .accepted()
        .values()
        .iter()
        .map(|value| value.value().clone())
        .collect()
}

async fn saved_groups_scenario(
    fava: &App,
    author: PublicKey,
    group_a: &SimpleGroup,
    group_b: &SimpleGroup,
) -> Result<(), Box<dyn Error>> {
    let saved = fava.subscribe(saved_by(Query::fixed(author)))?;
    let initial_revision = saved.snapshot().revision();
    let base = Timestamp::now().as_secs();

    let first = fava.to([group_a.relay.clone()]).publish(saved_builder(
        &[group_a],
        Timestamp::from_secs(base.saturating_sub(1)),
    )?)?;
    wait_publication(
        &first,
        &BTreeSet::from([group_a.relay.clone()]),
        "first saved-groups winner",
    )
    .await?;
    let first_state = wait_subscription(&saved, "first saved-groups projection", |state| {
        saved_values(state) == BTreeSet::from([group_a.clone()])
    })
    .await?;
    assert!(first_state.revision() > initial_revision);

    let second = fava
        .to([group_a.relay.clone()])
        .publish(saved_builder(&[group_b], Timestamp::from_secs(base))?)?;
    wait_publication(
        &second,
        &BTreeSet::from([group_a.relay.clone()]),
        "newer saved-groups winner",
    )
    .await?;
    let second_state = wait_subscription(&saved, "newer saved-groups projection", |state| {
        saved_values(state) == BTreeSet::from([group_b.clone()])
    })
    .await?;
    assert!(second_state.revision() > first_state.revision());
    println!(
        "scenario=reactive-saved-groups author={} before={} after={} same_query={}",
        author,
        group_a.id,
        group_b.id,
        saved.query().id().get()
    );
    Ok(())
}

async fn qualification_scenario(fava: &App, fixture: &Fixture) -> Result<(), Box<dyn Error>> {
    let group = group(
        format!("qualification-{}", std::process::id()),
        fixture.qualification.clone(),
    )?;
    let state = fava.subscribe(state_of(Query::fixed(group.clone())))?;
    let document = fava.relay_document(fixture.qualification.clone());
    wait_document(&document, "initial qualification NIP-11", |state| {
        matches!(state, RelayDocumentState::Present(document) if document.self_key.is_none())
    })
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
        let publication = fava.to([fixture.qualification.clone()]).publish(event)?;
        wait_publication(
            &publication,
            &BTreeSet::from([fixture.qualification.clone()]),
            role,
        )
        .await?;
    }

    let raw = fava.subscribe(Query::only_from(
        [Filter::new().ids([host_id, foreign_id])],
        [fixture.qualification.clone()],
    ))?;
    wait_event_ids(
        &raw,
        &fixture.qualification,
        BTreeSet::from([host_id, foreign_id]),
        "raw host and foreign metadata",
    )
    .await?;
    let unqualified = wait_subscription(&state, "initial unqualified metadata", |snapshot| {
        snapshot.accepted().values().is_empty()
            && relay_initial_response_complete(snapshot, &fixture.qualification)
            && document_source_ready(snapshot, &fixture.qualification)
    })
    .await?;
    let same_query = state.query().id();
    let before_revision = unqualified.revision();

    fixture.enable_qualification_self()?;
    fava.subscriptions()
        .refresh_relay_document(&fixture.qualification);
    let qualified = wait_subscription(&state, "metadata requalification", |snapshot| {
        states(snapshot).any(|value| {
            value.metadata.as_ref().is_some_and(|metadata| {
                metadata.record.event().id == host_id
                    && metadata.value.name.as_deref() == Some("host-qualified metadata")
            })
        })
    })
    .await?;
    assert_eq!(state.query().id(), same_query);
    assert!(qualified.revision() > before_revision);
    let value = states(&qualified).next().unwrap();
    let metadata = value.metadata.as_ref().unwrap();
    assert_eq!(
        metadata.record.event().pubkey,
        fixture.qualification_host.public_key()
    );
    assert_ne!(metadata.record.event().id, foreign_id);
    assert_eq!(
        metadata.record.occurrences(),
        &BTreeSet::from([fixture.qualification.clone()])
    );

    document.refresh();
    let actual = wait_document(&document, "refreshed qualification NIP-11", |state| {
        matches!(state, RelayDocumentState::Present(document) if document.self_key == Some(fixture.qualification_host.public_key()))
    })
    .await?;
    let RelayDocumentState::Present(actual) = actual.as_ref() else {
        unreachable!()
    };
    assert_eq!(actual.self_key, Some(metadata.record.event().pubkey));
    println!(
        "scenario=host-qualification group={} raw_events=2 typed_events=1 foreign_rejected={} refreshed_self={} same_query={}",
        group.id,
        foreign_id,
        metadata.record.event().pubkey,
        same_query.get()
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
