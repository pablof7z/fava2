//! API-only composition example.
//!
//! `FakeEventStore` and `FakePublishQueue` are compile-time placeholders. This
//! example starts no network work, storage I/O, reactive runtime, or executor.

use fava_api_contract_combined::{
    AuthDecision, BuildError, Fava, Login, PublicationSnapshot, PublicationState, PublishError,
    PublishSettings, QueryItem, QuerySnapshot, ReadOnly, RoutingState, Scope, SessionSwitchError,
    Stores, SubscribeError, auth, nip02, routers,
};
use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};

/// Fake configuration values only: the combined spike deliberately does not
/// define a store trait or claim any storage operation.
struct FakeEventStore;
struct FakePublishQueue;

#[allow(dead_code)]
#[derive(Debug)]
enum AppError {
    Build(BuildError),
    Subscribe(SubscribeError),
    Publish(PublishError),
    Switch(SessionSwitchError),
}

impl From<BuildError> for AppError {
    fn from(error: BuildError) -> Self {
        Self::Build(error)
    }
}

impl From<SubscribeError> for AppError {
    fn from(error: SubscribeError) -> Self {
        Self::Subscribe(error)
    }
}

impl From<PublishError> for AppError {
    fn from(error: PublishError) -> Self {
        Self::Publish(error)
    }
}

impl From<SessionSwitchError> for AppError {
    fn from(error: SessionSwitchError) -> Self {
        Self::Switch(error)
    }
}

/// Pending items expose their retained publication handle rather than a fake
/// signed `Event`; a real app can render either case from one query snapshot.
#[allow(dead_code)]
fn render_feed_item(item: &QueryItem<Event>) -> &'static str {
    match item {
        QueryItem::Accepted(_) => "accepted event",
        QueryItem::Pending(publication) => match publication.snapshot() {
            PublicationSnapshot::Pending(_) => "unsigned pending publication",
            PublicationSnapshot::Accepted(_) => "accepted publication",
        },
    }
}

/// Type-checks the app-facing composition. An application-owned dispatcher or
/// executor would decide when to poll this future; this prototype provides none.
#[allow(dead_code)]
async fn app() -> Result<(), AppError> {
    let required_acceptances = 2;
    let fava = Fava::new()
        .routers([
            routers::outbox(["wss://indexer.example"]),
            routers::hints(),
            routers::fallback(["wss://fallback.example"]),
        ])
        .auth_policies([auth::synchronous(|_| AuthDecision::NoDecision)])
        .publish_settings(PublishSettings {
            done_when: move |state| state.accepted_by().len() >= required_acceptances,
        })
        .stores(Stores {
            event_cache: FakeEventStore,
            publish_queue: FakePublishQueue,
        })
        .build()?;

    let alice = fava.sessions().login(Login::Private(Keys::generate()));
    let _observer = fava.sessions().login(Login::ReadOnly(ReadOnly::new(
        Keys::generate().public_key(),
    )));
    fava.sessions().switch(&alice)?;
    let other = Keys::generate().public_key();
    let relay = RelayUrl::parse("wss://relay.example").expect("literal relay URL");

    let feed = fava
        .scoped(Scope {
            relays: Some(vec![relay.clone()]),
            reuse_checks: None,
            from_stores: true,
            use_relays: true,
            only_those_relays: true,
        })
        .query()
        .kinds([1])
        .authors([
            nip02::followed_by(fava.sessions().current().public_key().live()),
            nip02::followed_by(other),
        ]);
    let subscription = fava.subscribe(feed)?;
    let snapshot: QuerySnapshot<Event> = subscription.snapshot();
    for item in &snapshot.items {
        let _rendered = render_feed_item(item);
    }

    let publication = fava
        .with_session(&alice)
        .scoped(Scope {
            relays: Some(vec![relay.clone()]),
            ..Scope::default()
        })
        .publish(EventBuilder::new(Kind::TextNote, "API-only draft"))
        .await?;
    let _publication_snapshot = publication.snapshot();
    let _publication_live: PublicationSnapshot = publication.live().snapshot();

    let signed = EventBuilder::new(Kind::TextNote, "already signed")
        .finalize(&Keys::generate())
        .expect("local example signing");
    let signed_publication = fava.publish(signed).await?;
    let _signed_snapshot = signed_publication.snapshot();

    // Completion is only a supplied function over a state value in this spike.
    let _ = fava.completion_reached(&PublicationState::new(RoutingState::AutomaticPending));
    Ok(())
}

fn main() {
    // Deliberately empty: no runtime/executor is part of this API-only crate.
}
