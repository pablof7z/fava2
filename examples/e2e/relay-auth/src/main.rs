use std::error::Error;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use fava::Fava;
use fava_accounts::{AccountError, Accounts};
use fava_event_store_memory::MemoryEventStore;
use fava_events::{Events, RelayUrl};
use fava_publications::{
    DeliveryState, MaterializationState, MemoryPublicationStore, Publication, Publications,
};
use fava_queries::{InitialResponse, InitialResponseOutcome, Query, SourceKind, ValueAssociation};
use fava_relays::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, RelayReadPhase, RelaySend, RelaySendEnd, RelaySendPhase,
};
use fava_signer_local::LocalSigner;
use fava_subscriptions::Subscription;
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey};
use tokio::sync::{mpsc, oneshot};

const OPERATION_TIMEOUT: Duration = Duration::from_secs(10);

type App = Fava<MemoryPublicationStore, MemoryEventStore>;
type AppPublication = Publication<MemoryPublicationStore, MemoryEventStore>;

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
}

fn account_result<T>(result: Result<T, AccountError>) -> Result<T, io::Error> {
    result.map_err(|error| io::Error::other(format!("account operation failed: {error:?}")))
}

fn assembly(accounts: Accounts) -> Result<(App, PolicyController), Box<dyn Error>> {
    let events = Events::new(MemoryEventStore::new())?;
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
            match state.materialization() {
                MaterializationState::Accepted { event_id } => return Ok(*event_id),
                MaterializationState::SigningRefused
                | MaterializationState::EventRefused
                | MaterializationState::EventAcceptanceFailed => {
                    return Err(io::Error::other(format!(
                        "publication materialization ended as {:?}",
                        state.materialization()
                    )));
                }
                MaterializationState::WaitingForSigner
                | MaterializationState::Signing
                | MaterializationState::AwaitingEventAcceptance { .. } => {}
            }
            changes
                .changed()
                .await
                .map_err(|_| io::Error::other("publication observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("publication materialization timed out"))??;
    Ok(event_id)
}

async fn wait_publication_delivery(
    publication: &AppPublication,
    expected: DeliveryState,
) -> Result<(), Box<dyn Error>> {
    let mut changes = publication.subscribe_changes();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = publication
                .current()
                .ok_or_else(|| io::Error::other("publication disappeared"))?;
            if state
                .deliveries()
                .any(|delivery| delivery.state() == expected)
            {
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

async fn wait_send(
    send: &RelaySend,
    predicate: impl Fn(&RelaySendPhase) -> bool,
) -> Result<Arc<fava_relays::RelaySendState>, Box<dyn Error>> {
    let mut live = send.live();
    let state = tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = send.snapshot();
            if predicate(&state.phase) {
                return Ok::<_, io::Error>(state);
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("relay send observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("relay send timed out"))??;
    Ok(state)
}

async fn wait_send_closed(send: &RelaySend) -> Result<(), Box<dyn Error>> {
    let mut live = send.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        while !live.is_closed() {
            if live.changed().await.is_err() && !live.is_closed() {
                return Err(io::Error::other("relay send observation failed"));
            }
        }
        Ok::<_, io::Error>(())
    })
    .await
    .map_err(|_| io::Error::other("relay send closure timed out"))??;
    Ok(())
}

async fn wait_subscription_event(
    subscription: &Subscription<Event>,
    event_id: EventId,
    relay: &RelayUrl,
) -> Result<(), Box<dyn Error>> {
    let mut live = subscription.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = subscription.snapshot();
            let event_present_with_occurrence = state.accepted().values().iter().any(|value| {
                value.value().id == event_id
                    && value
                        .associations()
                        .iter()
                        .filter_map(ValueAssociation::accepted_record)
                        .any(|record| record.occurrences().contains(relay))
            });
            let initial_succeeded = state.accepted().sources().iter().any(|source| {
                matches!(source.kind(), SourceKind::Relay { relay: source_relay } if source_relay == relay)
                    && matches!(
                        source.initial_response(),
                        InitialResponse::Processed {
                            outcome: InitialResponseOutcome::Succeeded,
                            ..
                        }
                    )
            });
            if event_present_with_occurrence && initial_succeeded {
                return Ok::<_, io::Error>(());
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("subscription observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other(format!("subscription read for {event_id} timed out")))??;
    Ok(())
}

async fn isolated_read_and_send(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
    alice: PublicKey,
    bob: PublicKey,
) -> Result<EventId, Box<dyn Error>> {
    let read = app.subscribe(Query::only_from(
        [Filter::new().author(bob).kind(Kind::TextNote).limit(1)],
        [relay.clone()],
    ))?;
    let read_prompt = policy.next().await?;
    assert_eq!(read_prompt.challenge.required_account, None);
    println!("scenario=isolation witness=1 read-policy-pending required_account=none");

    let publication = app
        .with_account(bob)
        .to([relay.clone()])
        .publish(EventBuilder::new(
            Kind::TextNote,
            "relay-auth disposable proof",
        ))?;
    let event_id = accepted_event_id(&publication).await?;
    let send_prompt = policy.next().await?;
    authenticate(send_prompt, Some(bob), bob);
    println!("scenario=isolation witness=2 bob-send-policy-decided while_read_pending=true");
    wait_publication_delivery(&publication, DeliveryState::Accepted).await?;
    println!("scenario=isolation witness=3 bob-delivery-accepted while_read_pending=true");

    authenticate(read_prompt, None, alice);
    wait_subscription_event(&read, event_id, relay).await?;
    println!(
        "scenario=isolation witness=4 alice-read-succeeded exact_event=true expected_relay_occurrence=true"
    );
    println!(
        "scenario=isolation read_account=alice send_account=bob event_id={} delivery=accepted read=succeeded-eose expected_relay_occurrence=true",
        event_id
    );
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
    let send = app.relay_send(relay.clone(), event);
    let prompt = policy.next().await?;
    authenticate(prompt, Some(account), account);
    println!("scenario=signer-availability witness=1 policy-decided");
    assert!(!app.can_sign_as(account));
    println!("scenario=signer-availability witness=2 signer-capability=unavailable");
    wait_send(&send, |phase| {
        matches!(phase, RelaySendPhase::Authenticating)
    })
    .await?;
    assert!(!app.can_sign_as(account));
    println!(
        "scenario=signer-availability witness=3 send=authenticating signer-capability=unavailable"
    );
    account_result(app.add_signer(Arc::new(LocalSigner::new(keys))))?;
    println!("scenario=signer-availability witness=4 signer-attached");
    wait_send(&send, |phase| {
        matches!(phase, RelaySendPhase::Accepted { .. })
    })
    .await?;
    println!("scenario=signer-availability waited=true delivery=accepted");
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
    let publication = app.to([relay.clone()]).publish(event)?;
    let prompt = policy.next().await?;
    decline(prompt, foreign);
    println!(
        "scenario=foreign-author witness=1 required_account=event-author account_present=false decision=decline"
    );
    wait_publication_delivery(&publication, DeliveryState::Stopped).await?;
    println!("scenario=foreign-author account_present=false decision=decline delivery=stopped");
    Ok(())
}

async fn rejected_authentication(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
    bob: &Keys,
    restricted: bool,
) -> Result<(), Box<dyn Error>> {
    let event = EventBuilder::new(Kind::TextNote, "relay rejects auth").finalize(bob)?;
    let send = app.relay_send(relay.clone(), event);
    let prompt = policy.next().await?;
    authenticate(prompt, Some(bob.public_key()), bob.public_key());
    println!(
        "scenario={} witness=1 authentication-sent",
        if restricted {
            "restricted"
        } else {
            "relay-rejection"
        }
    );
    let state = wait_send(&send, |phase| {
        matches!(
            phase,
            RelaySendPhase::Ended(RelaySendEnd::AuthenticationRefused { .. })
        )
    })
    .await?;
    let RelaySendPhase::Ended(RelaySendEnd::AuthenticationRefused { message }) = &state.phase
    else {
        unreachable!();
    };
    if restricted {
        assert!(
            message
                .as_deref()
                .is_some_and(|value| value.starts_with("restricted:"))
        );
        wait_send_closed(&send).await?;
        println!("scenario=restricted witness=2 terminal-observation=closed");
    }
    println!(
        "scenario={} result=authentication-refused",
        if restricted {
            "restricted"
        } else {
            "relay-rejection"
        }
    );
    Ok(())
}

async fn cancelled_policy(
    app: &App,
    policy: &mut PolicyController,
    relay: &RelayUrl,
) -> Result<(), Box<dyn Error>> {
    let read = app.relay_read(relay.clone(), [Filter::new().kind(Kind::TextNote)]);
    let mut prompt = policy.next().await?;
    println!("scenario=cancellation witness=1 policy-pending");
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
    let read = app.relay_read(relay.clone(), [Filter::new().kind(Kind::TextNote).limit(1)]);

    let mut obsolete_attempt = policy.next().await?;
    assert_eq!(obsolete_attempt.challenge.attempt, 1);
    println!("scenario=stale-results witness=1 attempt=1 policy-pending");
    let current_attempt = policy.next().await?;
    assert!(current_attempt.challenge.attempt > obsolete_attempt.challenge.attempt);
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
        "scenario=stale-results witness=2 attempt=2 old-policy-cancelled late-result=rejected"
    );

    let current_challenge_text = current_attempt.challenge.text.clone();
    authenticate(current_attempt, None, alice);
    let replacement_challenge = policy.next().await?;
    assert_eq!(
        replacement_challenge.challenge.attempt,
        read.snapshot().attempt
    );
    let replacement_challenge_text = replacement_challenge.challenge.text.clone();
    assert_ne!(replacement_challenge_text, current_challenge_text);
    authenticate(replacement_challenge, None, alice);
    println!("scenario=stale-results witness=3 replacement-challenge-same-attempt=true");

    let final_challenge = policy.next().await?;
    assert_eq!(final_challenge.challenge.attempt, read.snapshot().attempt);
    assert_ne!(final_challenge.challenge.text, current_challenge_text);
    assert_ne!(final_challenge.challenge.text, replacement_challenge_text);
    authenticate(final_challenge, None, alice);
    println!("scenario=stale-results witness=4 post-stale-ack-superseding-challenge=true");

    let mut live = read.live();
    tokio::time::timeout(OPERATION_TIMEOUT, async {
        loop {
            let state = read.snapshot();
            if state.attempt >= 2
                && state
                    .processed_initial_response
                    .as_ref()
                    .is_some_and(|response| response.attempt == state.attempt)
                && matches!(state.phase, RelayReadPhase::Receiving)
            {
                return Ok::<_, io::Error>(());
            }
            live.changed()
                .await
                .map_err(|_| io::Error::other("stale-result read observation closed"))?;
        }
    })
    .await
    .map_err(|_| io::Error::other("stale-result scenario timed out"))??;
    let state = read.snapshot();
    assert_eq!(
        state.last_interruption.as_ref().map(|value| value.attempt),
        Some(1)
    );
    println!(
        "scenario=stale-results attempts={} late_policy=rejected stale_auth_ok=ignored final_auth_ok=resumed_req replacement=processed-eose",
        state.attempt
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
