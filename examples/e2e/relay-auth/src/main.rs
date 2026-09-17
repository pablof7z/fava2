use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava::{Fava, Item, Match, Request, Scope, Sent, Sources, Subscription, Update};
use fava_accounts::{AccountError, Accounts};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Events, Source};
use fava_publications::{MemoryPublicationStore, Publication, Publications};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy,
};
use fava_signer_local::LocalSigner;
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{
    EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl,
};
use tokio::sync::{mpsc, oneshot};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a send whose AUTH waits for a missing signer is watched staying
/// unsettled. Without that wait, the relay's `auth-required:` refusal would
/// settle it within milliseconds.
const SIGNER_WAIT_OBSERVATION: Duration = Duration::from_millis(500);

type App = Fava<MemoryPublicationStore>;
type AppPublication = Publication<MemoryPublicationStore>;
static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

fn event_store() -> Result<SqliteEventStore, Box<dyn Error>> {
    let path = std::env::temp_dir().join(format!(
        "fava2-relay-auth-{}-{}.db",
        std::process::id(),
        NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(SqliteEventStore::create(path, Default::default())?)
}

struct Options {
    accept: RelayUrl,
    decline: RelayUrl,
    reject: RelayUrl,
    restricted: RelayUrl,
    stale: RelayUrl,
}

impl Options {
    fn from_env() -> Result<Self, Box<dyn Error>> {
        Ok(Self {
            accept: loopback_env("FAVA_E2E_AUTH_ACCEPT_URL")?,
            decline: loopback_env("FAVA_E2E_AUTH_DECLINE_URL")?,
            reject: loopback_env("FAVA_E2E_AUTH_REJECT_URL")?,
            restricted: loopback_env("FAVA_E2E_AUTH_RESTRICTED_URL")?,
            stale: loopback_env("FAVA_E2E_AUTH_STALE_URL")?,
        })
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

struct PolicyPrompt {
    challenge: AuthenticationChallenge,
    answer: oneshot::Sender<AuthenticationDecision>,
}

struct AppPolicy {
    prompts: mpsc::UnboundedSender<PolicyPrompt>,
}

impl AuthenticationPolicy for AppPolicy {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let (answer, decision) = oneshot::channel();
        let sent = self.prompts.send(PolicyPrompt { challenge, answer });
        Box::pin(async move {
            if sent.is_err() {
                return AuthenticationDecision::Decline;
            }
            decision.await.unwrap_or(AuthenticationDecision::Decline)
        })
    }
}

struct PolicyController {
    prompts: mpsc::UnboundedReceiver<PolicyPrompt>,
}

impl PolicyController {
    async fn next(&mut self) -> Result<PolicyPrompt, Box<dyn Error>> {
        tokio::time::timeout(OPERATION_TIMEOUT, self.prompts.recv())
            .await
            .map_err(|_| io::Error::other("authentication policy was not invoked"))?
            .ok_or_else(|| io::Error::other("authentication policy closed").into())
    }

    /// No decision is being asked for.
    fn idle(&mut self) -> bool {
        matches!(
            self.prompts.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        )
    }
}

fn account_result<T>(result: Result<T, AccountError>) -> Result<T, io::Error> {
    result.map_err(|error| io::Error::other(format!("account operation failed: {error:?}")))
}

fn assembly(accounts: Accounts) -> Result<(App, PolicyController), Box<dyn Error>> {
    let events = Events::new(event_store()?);
    let publications = Publications::new(
        MemoryPublicationStore::new(),
        accounts.clone(),
        events.clone(),
    )?;
    let (prompts, receiver) = mpsc::unbounded_channel();
    Ok((
        Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            Arc::new(WebSocketTransport::new()),
            Arc::new(AppPolicy { prompts }),
        ),
        PolicyController { prompts: receiver },
    ))
}

fn authenticate(prompt: PolicyPrompt, expected: Option<PublicKey>, account: PublicKey) {
    assert_eq!(prompt.challenge.required_account, expected);
    prompt
        .answer
        .send(AuthenticationDecision::Authenticate { account })
        .expect("current policy decision is still awaited");
}

fn decline(prompt: PolicyPrompt, expected: PublicKey) {
    assert_eq!(prompt.challenge.required_account, Some(expected));
    prompt
        .answer
        .send(AuthenticationDecision::Decline)
        .expect("current policy decision is still awaited");
}

async fn accepted_event_id(publication: &AppPublication) -> Result<EventId, Box<dyn Error>> {
    let mut changes = publication.subscribe_changes();
    let event_id = tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if let Some(error) = state.error() {
                return Err(io::Error::other(format!("publication failed: {error}")));
            }
            if let Some(event) = state.event() {
                return Ok(event.id);
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other("publication observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("publication signing timed out"))??;
    Ok(event_id)
}

async fn wait_publication_delivery(
    publication: &AppPublication,
    expected: fn(&Sent) -> bool,
) -> Result<(), Box<dyn Error>> {
    let mut changes = publication.subscribe_changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if state.answers().any(|(_, answer)| expected(answer)) {
                return Ok::<_, io::Error>(());
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other("publication observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("publication delivery timed out"))??;
    Ok(())
}

fn subscribe_from(
    app: &App,
    relay: &RelayUrl,
    filter: Filter,
) -> Result<Subscription, Box<dyn Error>> {
    Ok(app
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Sources::default()
            },
            ..Scope::default()
        })?
        .subscribe(Request::new([filter]))?)
}

/// Reads the subscription until this relay's EOSE.
async fn read_until_eose(read: &mut Subscription, relay: &RelayUrl) -> Result<(), Box<dyn Error>> {
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            match read.next().await {
                Some(Item::Eose(answered)) if answered == *relay => return Ok(()),
                Some(Item::Closed {
                    relay: closed,
                    message,
                }) if closed == *relay => {
                    return Err(io::Error::other(format!(
                        "the relay closed the REQ: {message}"
                    )));
                }
                Some(_) => {}
                None => return Err(io::Error::other("the subscription ended before EOSE")),
            }
        }
    })
    .await
    .map_err(|_| io::Error::other("the REQ's EOSE timed out"))?
    .map_err(Into::into)
}

fn cached_ids_from(
    app: &App,
    relay: &RelayUrl,
    filter: Filter,
) -> Result<Vec<EventId>, Box<dyn Error>> {
    let source = Source::Relay(relay.clone());
    let cached = app
        .scoped(Scope {
            sources: Sources {
                relays: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        })?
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

async fn settled(send: impl Future<Output = Option<Sent>>) -> Result<Sent, Box<dyn Error>> {
    tokio::time::timeout(OPERATION_TIMEOUT, send)
        .await
        .map_err(|_| io::Error::other("the relay's answer to the send timed out"))?
        .ok_or_else(|| io::Error::other("fava shut down before the relay answered").into())
}

async fn isolated_read_and_send(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
    alice: PublicKey,
    bob: PublicKey,
) -> Result<EventId, Box<dyn Error>> {
    let filter = Filter::new().author(bob).kind(Kind::TextNote).limit(1);
    let mut read = subscribe_from(app, relay, filter.clone())?;
    let read_prompt = policy.next().await?;
    assert_eq!(read_prompt.challenge.required_account, None);
    println!("scenario=isolation witness=1 read-policy-pending required_account=none");

    let publication = app
        .scoped(Scope {
            account: Update::set(Some(bob)),
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Sources::default()
            },
        })?
        .publish(EventBuilder::new(
            Kind::TextNote,
            "relay-auth disposable proof",
        ))?;
    let event_id = accepted_event_id(&publication).await?;
    let send_prompt = policy.next().await?;
    authenticate(send_prompt, Some(bob), bob);
    println!("scenario=isolation witness=2 bob-send-policy-decided while_read_pending=true");
    wait_publication_delivery(&publication, |state| matches!(state, Sent::Accepted { .. })).await?;
    println!("scenario=isolation witness=3 bob-delivery-accepted while_read_pending=true");

    authenticate(read_prompt, None, alice);
    read_until_eose(&mut read, relay).await?;
    let sent = cached_ids_from(app, relay, filter)?;
    assert_eq!(sent, vec![event_id]);
    println!(
        "scenario=isolation witness=4 alice-read-succeeded exact_event=true sent_by_relay=true"
    );
    println!(
        "scenario=isolation read_account=alice send_account=bob event_id={} delivery=accepted read=event-then-eose sent_by_relay=true",
        event_id
    );
    drop(read);
    let connected = app.relays().relay(relay.clone()).connected();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        while *connected.snapshot() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .map_err(|_| io::Error::other("read subscription did not release its relay"))?;
    Ok(event_id)
}

async fn signer_availability(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
) -> Result<(), Box<dyn Error>> {
    let keys = Keys::generate();
    let account = keys.public_key();
    account_result(app.add_account(account))?;
    let event = EventBuilder::new(Kind::TextNote, "late signer").finalize(&keys)?;
    let send = app.relays().relay(relay.clone()).send(event);
    tokio::pin!(send);
    let prompt = policy.next().await?;
    authenticate(prompt, Some(account), account);
    println!("scenario=signer-availability witness=1 policy-decided");
    assert!(!app.can_sign_as(account));
    println!("scenario=signer-availability witness=2 signer-capability=unavailable");
    let early = tokio::time::timeout(SIGNER_WAIT_OBSERVATION, &mut send).await;
    assert!(
        early.is_err(),
        "the send settled without its signer: {early:?}"
    );
    assert!(!app.can_sign_as(account));
    println!(
        "scenario=signer-availability witness=3 send=unsettled signer-capability=unavailable observation_ms={}",
        SIGNER_WAIT_OBSERVATION.as_millis()
    );
    account_result(app.add_signer(Arc::new(LocalSigner::new(keys))))?;
    println!("scenario=signer-availability witness=4 signer-attached");
    let answer = settled(send).await?;
    assert!(
        matches!(answer, Sent::Accepted { .. }),
        "the relay did not accept the late signer's send: {answer:?}"
    );
    println!("scenario=signer-availability waited=true send=accepted");
    Ok(())
}

async fn foreign_author_decline(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
) -> Result<(), Box<dyn Error>> {
    let foreign_keys = Keys::generate();
    let foreign = foreign_keys.public_key();
    assert!(app.account_state().account(foreign).is_none());
    let event = EventBuilder::new(Kind::TextNote, "foreign author").finalize(&foreign_keys)?;
    let publication = app
        .scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Sources::default()
            },
            ..Scope::default()
        })?
        .publish(event)?;
    let prompt = policy.next().await?;
    decline(prompt, foreign);
    println!(
        "scenario=foreign-author witness=1 required_account=event-author account_present=false decision=decline"
    );
    // A declined AUTH refuses the send with the relay's `auth-required:` answer.
    wait_publication_delivery(&publication, |state| matches!(state, Sent::Refused { .. })).await?;
    assert!(policy.idle());
    println!("scenario=foreign-author account_present=false decision=decline delivery=refused");
    Ok(())
}

async fn rejected_authentication(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
    bob: &Keys,
    restricted: bool,
) -> Result<(), Box<dyn Error>> {
    let scenario = if restricted {
        "restricted"
    } else {
        "relay-rejection"
    };
    let event = EventBuilder::new(Kind::TextNote, "relay rejects auth").finalize(bob)?;
    let send = app.relays().relay(relay.clone()).send(event);
    let prompt = policy.next().await?;
    authenticate(prompt, Some(bob.public_key()), bob.public_key());
    println!("scenario={scenario} witness=1 authentication-sent");
    // The relay refused the AUTH: the send is refused with that answer.
    let Sent::Refused { message } = settled(send).await? else {
        return Err(io::Error::other("a send whose AUTH was refused was accepted").into());
    };
    let prefix = if restricted { "restricted:" } else { "error:" };
    assert!(
        message.starts_with(prefix),
        "the send was refused with {message:?}, not the relay's AUTH answer"
    );
    if restricted {
        println!("scenario=restricted witness=2 terminal-observation=settled");
    }
    assert!(policy.idle());
    println!("scenario={scenario} result=refused-with-auth-answer policy_retry=none");
    Ok(())
}

async fn cancelled_policy(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
) -> Result<(), Box<dyn Error>> {
    let read = subscribe_from(app, relay, Filter::new().kind(Kind::TextNote))?;
    let mut prompt = policy.next().await?;
    assert_eq!(prompt.challenge.required_account, None);
    println!("scenario=cancellation witness=1 policy-pending");
    // The REQ held the relay's last handle: releasing it closes the
    // connection that asked.
    drop(read);
    tokio::time::timeout(OPERATION_TIMEOUT, prompt.answer.closed())
        .await
        .map_err(|_| io::Error::other("released operation did not cancel its policy future"))?;
    assert!(prompt.answer.send(AuthenticationDecision::Decline).is_err());
    println!("scenario=cancellation witness=2 policy-future-cancelled late-result=rejected");
    println!("scenario=cancellation late_policy_result=rejected");
    Ok(())
}

async fn stale_results(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
    alice: PublicKey,
) -> Result<(), Box<dyn Error>> {
    let mut read = subscribe_from(app, relay, Filter::new().kind(Kind::TextNote).limit(1))?;

    let mut obsolete_attempt = policy.next().await?;
    assert_eq!(obsolete_attempt.challenge.attempt, 1);
    println!("scenario=stale-results witness=1 attempt=1 policy-pending");
    let current_attempt = policy.next().await?;
    let attempt = current_attempt.challenge.attempt;
    assert!(attempt > obsolete_attempt.challenge.attempt);
    tokio::time::timeout(OPERATION_TIMEOUT, obsolete_attempt.answer.closed())
        .await
        .map_err(|_| io::Error::other("superseded attempt still awaited its policy result"))?;
    assert!(
        obsolete_attempt
            .answer
            .send(AuthenticationDecision::Authenticate { account: alice })
            .is_err()
    );
    println!(
        "scenario=stale-results witness=2 attempt={attempt} old-policy-cancelled late-result=rejected"
    );

    let current_challenge_text = current_attempt.challenge.text.clone();
    authenticate(current_attempt, None, alice);
    let replacement_challenge = policy.next().await?;
    assert_eq!(replacement_challenge.challenge.attempt, attempt);
    let replacement_challenge_text = replacement_challenge.challenge.text.clone();
    assert_ne!(replacement_challenge_text, current_challenge_text);
    authenticate(replacement_challenge, None, alice);
    println!("scenario=stale-results witness=3 replacement-challenge-same-attempt=true");

    let final_challenge = policy.next().await?;
    assert_eq!(final_challenge.challenge.attempt, attempt);
    assert_ne!(final_challenge.challenge.text, current_challenge_text);
    assert_ne!(final_challenge.challenge.text, replacement_challenge_text);
    authenticate(final_challenge, None, alice);
    println!("scenario=stale-results witness=4 post-stale-ack-superseding-challenge=true");

    // After the final acknowledgement the resent REQ gets EOSE, and nothing
    // closed it before.
    read_until_eose(&mut read, relay).await?;
    println!(
        "scenario=stale-results attempts={attempt} late_policy=rejected stale_auth_ok=ignored final_auth_ok=resumed_req replacement=eose"
    );
    Ok(())
}

async fn run() -> Result<(), Box<dyn Error>> {
    let options = Options::from_env()?;
    let alice_keys = Keys::generate();
    let bob_keys = Keys::generate();
    let alice = alice_keys.public_key();
    let bob = bob_keys.public_key();
    let accounts = Accounts::new();
    account_result(accounts.add_signer(Arc::new(LocalSigner::new(alice_keys))))?;
    account_result(accounts.add_signer(Arc::new(LocalSigner::new(bob_keys.clone()))))?;
    account_result(accounts.select_account(alice))?;
    let (app, mut policy) = assembly(accounts)?;

    isolated_read_and_send(&app, &mut policy, &options.accept, alice, bob).await?;
    signer_availability(&app, &mut policy, &options.accept).await?;
    foreign_author_decline(&app, &mut policy, &options.decline).await?;
    rejected_authentication(&app, &mut policy, &options.reject, &bob_keys, false).await?;
    rejected_authentication(&app, &mut policy, &options.restricted, &bob_keys, true).await?;
    cancelled_policy(&app, &mut policy, &options.accept).await?;
    stale_results(&app, &mut policy, &options.stale, alice).await?;
    app.shutdown().await;
    println!("scenarios=7 result=passed");
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    run().await
}
