use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, FavaHandle, Item, Match, Request, Scope, ScopeError, Sources, Update};
use fava_accounts::{AccountError, Accounts, Signer, SignerAvailability, SignerError};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Events, Source};
use fava_publications::{
    EventInput, MemoryPublicationStore, Publication, PublicationState, Publications, PublishError,
    WriteRelays,
};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy,
};
use fava_signer_local::LocalSigner;
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl,
    UnsignedEvent,
};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
type App = Fava<MemoryPublicationStore>;
type AppPublication = Publication<MemoryPublicationStore>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

fn scoped(
    fava: &App,
    account: Option<PublicKey>,
    relays: impl IntoIterator<Item = RelayUrl>,
) -> Result<FavaHandle<MemoryPublicationStore>, ScopeError> {
    fava.scoped(Scope {
        account: account.map_or(Update::Inherit, |account| Update::set(Some(account))),
        sources: Sources {
            on_relays: Some(relays.into_iter().collect()),
            ..Sources::default()
        },
    })
}

#[derive(Clone, Default)]
struct RecordingDecline {
    challenges: Arc<Mutex<Vec<AuthenticationChallenge>>>,
}

impl AuthenticationPolicy for RecordingDecline {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        self.challenges
            .lock()
            .expect("authentication observations lock poisoned")
            .push(challenge);
        Box::pin(async { AuthenticationDecision::Decline })
    }
}

struct TemporarilyUnavailableSigner {
    public_key: PublicKey,
}

impl Signer for TemporarilyUnavailableSigner {
    fn public_key(&self) -> PublicKey {
        self.public_key
    }

    fn availability(&self) -> SignerAvailability {
        SignerAvailability::Unavailable
    }

    fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
        panic!("an unavailable signer must not be called")
    }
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

fn account_result<T>(result: Result<T, AccountError>) -> Result<T, io::Error> {
    result.map_err(|error| io::Error::other(format!("account operation failed: {error:?}")))
}

fn assembly(policy: RecordingDecline) -> Result<(App, Events), Box<dyn Error>> {
    let accounts = Accounts::new();
    let path = std::env::temp_dir().join(format!(
        "fava2-publish-as-account-{}-{}.db",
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
    let fava = Fava::with_transport_and_authentication(
        accounts,
        events.clone(),
        publications,
        Arc::new(WebSocketTransport::new()),
        Arc::new(policy),
    );
    Ok((fava, events))
}

fn stored_events(events: &Events) -> Result<usize, Box<dyn Error>> {
    let (_, opening) = events.watch(vec![Filter::new()])?;
    Ok(opening.len())
}

async fn wait_for_publication(
    publication: &AppPublication,
    condition: impl Fn(&PublicationState) -> bool,
    description: &str,
) -> Result<PublicationState, Box<dyn Error>> {
    let mut changes = publication.subscribe_changes();
    let state = tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if condition(&state) {
                return Ok::<_, io::Error>(state);
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other("publication observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("{description} exceeded ten seconds")))??;
    Ok(state)
}

async fn wait_for_acceptance(
    publication: &AppPublication,
    relay: &RelayUrl,
    expected_author: PublicKey,
) -> Result<EventId, Box<dyn Error>> {
    let state = wait_for_publication(
        publication,
        |state| state.all_destinations_accepted(),
        "relay acceptance",
    )
    .await?;
    assert_eq!(state.author(), expected_author);
    assert!(state.is_terminal());
    assert!(publication.route().is_none());
    assert!(
        matches!(state.write_relays(), WriteRelays::To(relays) if relays == &BTreeSet::from([relay.clone()]))
    );
    let event_id = state
        .event()
        .map(|event| event.id)
        .ok_or_else(|| io::Error::other(format!("accepted publication has no event: {state:?}")))?;
    let answer = state
        .answer(relay)
        .ok_or_else(|| io::Error::other("exact relay answer is absent"))?;
    assert!(matches!(answer, fava::Sent::Accepted { .. }));
    Ok(event_id)
}

/// Asks only `relay` for `requested` and returns what reaches the subscription.
async fn query_expect(
    fava: &App,
    relay: &RelayUrl,
    requested: impl IntoIterator<Item = EventId>,
    expected: impl IntoIterator<Item = EventId>,
) -> Result<Vec<Event>, Box<dyn Error>> {
    let expected = expected.into_iter().collect::<BTreeSet<_>>();
    let source = Source::Relay(relay.clone());
    let filters = vec![Filter::new().ids(requested)];
    let mut subscription = scoped(fava, None, [relay.clone()])?.subscribe(filters.clone())?;
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            match subscription.next().await {
                Some(Item::Eose(answered)) if answered == *relay => return Ok(()),
                Some(Item::Closed {
                    relay: closed,
                    message,
                }) if closed == *relay => {
                    return Err(io::Error::other(format!(
                        "relay closed the REQ before EOSE: {message}"
                    )));
                }
                Some(_) => {}
                None => return Err(io::Error::other("subscription ended before EOSE")),
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("relay REQ exceeded ten seconds"))??;
    let cached = fava
        .scoped(Scope {
            sources: Sources {
                relays: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        })?
        .subscribe(Request::new(filters))?;
    let events = cached
        .live()
        .snapshot()
        .events
        .values()
        .filter(|event| event.sources().contains(&source))
        .filter_map(|event| match event {
            Match::Signed(event) => Some(Event::clone(event.event())),
            Match::Unsigned(_, _) => None,
        })
        .collect::<Vec<_>>();
    let ids = events.iter().map(|event| event.id).collect::<BTreeSet<_>>();
    if ids != expected || ids.len() != events.len() {
        return Err(io::Error::other(format!(
            "relay sent {ids:?} before EOSE, expected {expected:?}"
        ))
        .into());
    }
    Ok(events)
}

async fn run() -> Result<(), Box<dyn Error>> {
    let relay = loopback_env("FAVA_E2E_RELAY_URL")?;
    let auth_relay = loopback_env("FAVA_E2E_AUTH_RELAY_URL")?;
    if relay == auth_relay {
        return Err(io::Error::other("ordinary and authentication fixtures must differ").into());
    }

    let policy = RecordingDecline::default();
    let (fava, events) = assembly(policy.clone())?;
    let alice_keys = Keys::generate();
    let bob_keys = Keys::generate();
    let foreign_keys = Keys::generate();
    let alice = account_result(fava.log_in(Arc::new(LocalSigner::new(alice_keys))))?;
    let bob = account_result(fava.log_in(Arc::new(LocalSigner::new(bob_keys))))?;
    account_result(fava.switch_account(alice))?;

    let before_refusal = fava.publications().current();
    fava.clear_current_account();
    assert!(matches!(
        scoped(&fava, None, [relay.clone()])?
            .publish(EventBuilder::new(Kind::TextNote, "no signer")),
        Err(PublishError::NoCurrentAccount { .. })
    ));
    let after_refusal = fava.publications().current();
    assert_eq!(after_refusal.revision(), before_refusal.revision());
    assert_eq!(
        after_refusal.publications().count(),
        before_refusal.publications().count()
    );
    account_result(fava.switch_account(alice))?;

    let no_signer = Keys::generate().public_key();
    account_result(fava.add_account(no_signer))?;
    let publications_before_no_signer = fava.publications().current();
    let events_before_no_signer = stored_events(&events)?;
    let no_signer_result = scoped(&fava, Some(no_signer), [relay.clone()])?.publish(
        EventBuilder::new(Kind::TextNote, "account has no attached signer"),
    );
    let publications_after_no_signer = fava.publications().current();
    let events_after_no_signer = stored_events(&events)?;
    assert!(matches!(
        no_signer_result,
        Err(PublishError::NoSigner { account, .. }) if account == no_signer
    ));
    assert_eq!(publications_after_no_signer, publications_before_no_signer);
    assert_eq!(events_after_no_signer, events_before_no_signer);

    let unavailable = Keys::generate().public_key();
    account_result(fava.add_signer(Arc::new(TemporarilyUnavailableSigner {
        public_key: unavailable,
    })))?;
    assert_eq!(
        fava.account_state()
            .account(unavailable)
            .unwrap()
            .signer_availability(),
        Some(SignerAvailability::Unavailable)
    );
    let publications_before_unavailable = fava.publications().current();
    let events_before_unavailable = stored_events(&events)?;
    let unavailable_publication = scoped(&fava, Some(unavailable), [relay.clone()])?.publish(
        EventBuilder::new(Kind::TextNote, "attached signer temporarily unavailable"),
    )?;
    let unavailable_state = unavailable_publication.current().unwrap();
    assert_eq!(unavailable_state.author(), unavailable);
    assert!(
        unavailable_state.event().is_none() && unavailable_state.error().is_none(),
        "the publication waits for its signer"
    );
    assert!(unavailable_state.answers().next().is_none());
    assert!(unavailable_publication.route().is_none());
    assert_eq!(
        fava.publications().current().publications().count(),
        publications_before_unavailable.publications().count() + 1
    );
    assert!(fava.publications().current().revision() > publications_before_unavailable.revision());
    assert_eq!(stored_events(&events)?, events_before_unavailable);

    let alice_publication = scoped(&fava, None, [relay.clone()])?
        .publish(EventBuilder::new(Kind::TextNote, "gm from alice"))?;
    assert_eq!(alice_publication.current().unwrap().author(), alice);
    account_result(fava.switch_account(bob))?;
    let alice_id = wait_for_acceptance(&alice_publication, &relay, alice).await?;
    assert_eq!(alice_publication.current().unwrap().author(), alice);
    account_result(fava.switch_account(alice))?;

    let bob_publication = scoped(&fava, Some(bob), [relay.clone()])?
        .publish(EventBuilder::new(Kind::TextNote, "gm from bob"))?;
    assert_eq!(fava.current_account(), Some(alice));
    let bob_id = wait_for_acceptance(&bob_publication, &relay, bob).await?;

    let publications_before_sign = fava.publications().current();
    let events_before_sign = stored_events(&events)?;
    let bob_signed = scoped(&fava, Some(bob), std::iter::empty())?
        .sign(EventBuilder::new(Kind::TextNote, "bob signed first"))?;
    assert_eq!(bob_signed.pubkey, bob);
    bob_signed.verify()?;
    assert_eq!(fava.current_account(), Some(alice));
    assert_eq!(
        fava.publications().current().revision(),
        publications_before_sign.revision()
    );
    assert_eq!(
        fava.publications().current().publications().count(),
        publications_before_sign.publications().count()
    );
    assert_eq!(stored_events(&events)?, events_before_sign);
    let bob_signed_id = bob_signed.id;
    assert!(
        query_expect(&fava, &relay, [bob_signed_id], [])
            .await?
            .is_empty()
    );

    let bob_signed_publication =
        scoped(&fava, None, [relay.clone()])?.publish(bob_signed.clone())?;
    assert!(matches!(
        bob_signed_publication.current().unwrap().input(),
        EventInput::Signed(event) if event == &bob_signed
    ));
    let materialized_bob_signed_id =
        wait_for_acceptance(&bob_signed_publication, &relay, bob).await?;
    assert_eq!(materialized_bob_signed_id, bob_signed_id);

    let foreign =
        EventBuilder::new(Kind::TextNote, "signed outside Accounts").finalize(&foreign_keys)?;
    let foreign_author = foreign.pubkey;
    foreign.verify()?;
    assert!(
        !fava
            .account_state()
            .accounts()
            .iter()
            .any(|account| account.public_key() == foreign_author)
    );
    let foreign_id = foreign.id;
    let foreign_publication = scoped(&fava, None, [relay.clone()])?.publish(foreign.clone())?;
    let materialized_foreign_id =
        wait_for_acceptance(&foreign_publication, &relay, foreign_author).await?;
    assert_eq!(materialized_foreign_id, foreign_id);

    let expected = BTreeMap::from([
        (alice_id, (alice, "gm from alice")),
        (bob_id, (bob, "gm from bob")),
        (bob_signed_id, (bob, "bob signed first")),
        (foreign_id, (foreign_author, "signed outside Accounts")),
    ]);
    let relayed = query_expect(
        &fava,
        &relay,
        expected.keys().copied(),
        expected.keys().copied(),
    )
    .await?;
    assert_eq!(relayed.len(), expected.len());
    let mut relayed_by_id = BTreeMap::new();
    for event in relayed {
        event.verify()?;
        let (author, content) = expected
            .get(&event.id)
            .ok_or_else(|| io::Error::other("relay returned an unexpected event"))?;
        assert_eq!(&event.pubkey, author);
        assert_eq!(&event.content, content);
        relayed_by_id.insert(event.id, event);
    }

    for (event_id, author) in [
        (alice_id, alice),
        (bob_id, bob),
        (foreign_id, foreign_author),
    ] {
        let event = relayed_by_id
            .get(&event_id)
            .ok_or_else(|| io::Error::other("accepted relay event is absent"))?
            .clone();
        let publication = scoped(&fava, None, [auth_relay.clone()])?.publish(event)?;
        // The relay answers the send `auth-required:`; the policy declines,
        // so the send is refused with the relay's message.
        let state = wait_for_publication(
            &publication,
            |state| state.is_terminal() && state.answer(&auth_relay).is_some(),
            "declined authentication delivery",
        )
        .await?;
        assert_eq!(state.author(), author);
        assert!(!state.all_destinations_accepted());
        let refusal = state.answer(&auth_relay).unwrap();
        assert!(
            matches!(refusal, fava::Sent::Refused { message } if message.starts_with("auth-required:")),
            "the delivery keeps the relay's auth-required answer: {refusal:?}"
        );
    }
    let challenges = policy
        .challenges
        .lock()
        .expect("authentication observations lock poisoned");
    assert_eq!(challenges.len(), 3);
    assert!(
        challenges
            .iter()
            .all(|challenge| challenge.relay == auth_relay)
    );
    assert_eq!(
        challenges
            .iter()
            .filter_map(|challenge| challenge.required_account)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([alice, bob, foreign_author])
    );

    println!("scenario=no-current-account publication_accepted=false state_unchanged=true");
    println!(
        "scenario=no-attached-signer author={} publication_accepted=false state_unchanged=true",
        no_signer
    );
    println!(
        "scenario=temporarily-unavailable-signer author={} publication_accepted=true event=unsigned",
        unavailable
    );
    println!(
        "scenario=current-account author={} event={} delivery=accepted",
        alice, alice_id
    );
    println!(
        "scenario=one-call-account current={} author={} event={} delivery=accepted",
        alice, bob, bob_id
    );
    println!(
        "scenario=direct-sign author={} event={} durable_before_publish=false",
        bob, bob_signed_id
    );
    println!(
        "scenario=signed-publication author={} event={} identity=unchanged delivery=accepted",
        bob, bob_signed_id
    );
    println!(
        "scenario=foreign-signed author={} event={} account_present=false unauthenticated_delivery=accepted",
        foreign_author, foreign_id
    );
    println!(
        "scenario=auth-required required_accounts=[{},{},{}] policy=declined deliveries=refused",
        alice, bob, foreign_author
    );
    println!(
        "result=passed real_signed_events=4 ordinary_relay_acceptances=4 authenticated_relay_challenges=3"
    );
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    run().await
}
