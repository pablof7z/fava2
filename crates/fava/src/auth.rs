//! NIP-42 authentication policy recipes and shipped policies for [`Fava`](crate::Fava).

use std::sync::Arc;

use fava_events::FavaEvents;
use fava_live::Live;
use fava_observations::FavaObservations;
use fava_primitives::{Event, FilterSnapshot, KIND_RELAY_LIST, RelayUrl, Tag};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy,
};
use fava_scope::Session;

/// Lower-layer context passed to [`PreparedAuthPolicy::new`] during
/// [`FavaBuilder::build`](crate::FavaBuilder::build), before [`FavaRelayPools`](fava_relay_pools::FavaRelayPools)
/// is constructed.
///
/// Exposes only owners strictly below `FavaRelayPools` (`FavaEvents`, `FavaObservations`, and
/// read-only `session()`), so auth policies can read cached events and the current session without
/// forming an ownership cycle back into [`Fava`](crate::Fava).
#[derive(Clone)]
pub struct AuthContext {
    events: FavaEvents,
    observations: FavaObservations,
    session: Live<Option<Session>>,
}

impl AuthContext {
    pub(crate) fn new(
        events: FavaEvents,
        observations: FavaObservations,
        session: Live<Option<Session>>,
    ) -> Self {
        Self {
            events,
            observations,
            session,
        }
    }

    /// Event input and cache query handle.
    pub fn events(&self) -> FavaEvents {
        self.events.clone()
    }

    /// Live and one-shot cache observation handle.
    pub fn observations(&self) -> FavaObservations {
        self.observations.clone()
    }

    /// The currently logged-in session, read-only.
    pub fn session(&self) -> Live<Option<Session>> {
        self.session.clone()
    }
}

/// What a prepared auth policy does for each `Fava`: build one policy bound to its [`AuthContext`].
type BuildPolicy = Arc<dyn Fn(&AuthContext) -> Arc<dyn AuthenticationPolicy> + Send + Sync>;

/// An authentication policy whose construction runs during
/// [`FavaBuilder::build`](crate::FavaBuilder::build) with an [`AuthContext`], before the relay
/// pool is constructed.
///
/// ```text
/// let fava = Fava::builder(store, cache, pool)
///     .auth_policies([AcceptUserRelays::prepare(), Decline.into()])
///     .build()?;
/// ```
///
/// A prepared policy is a recipe: each `Fava` it is listed for builds its own policy from it, so
/// one value can be listed for several (a Swift app holds it as an object and cannot give it up).
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct PreparedAuthPolicy(pub(crate) BuildPolicy);

impl PreparedAuthPolicy {
    /// Builds the policy when [`FavaBuilder::build`](crate::FavaBuilder::build) assembles, with
    /// the [`AuthContext`] of lower-layer owners, once for each `Fava` this value is listed for.
    pub fn new<P: AuthenticationPolicy>(
        build: impl Fn(&AuthContext) -> P + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(move |ctx| Arc::new(build(ctx))))
    }
    /// Wraps an already-constructed shared policy so it is reused by every `Fava` this value is
    /// listed for.
    pub fn from_arc(policy: Arc<dyn AuthenticationPolicy>) -> Self {
        Self(Arc::new(move |_| Arc::clone(&policy)))
    }
}

impl<P: AuthenticationPolicy> From<P> for PreparedAuthPolicy {
    fn from(policy: P) -> Self {
        let policy: Arc<dyn AuthenticationPolicy> = Arc::new(policy);
        Self::from_arc(policy)
    }
}

/// Shipped NIP-42 policy that automatically authenticates to relays declared in the acting
/// account's current NIP-65 relay list (kind `10002`).
///
/// Retains only `FavaObservations` and a read-only `Live<Option<Session>>` from [`AuthContext`],
/// sitting strictly below `FavaRelayPools` with zero reference cycles. Matches any `r` tag that is
/// unmarked, `read`, or `write` (canonicalized via [`RelayUrl::parse`]) and falls through (`None`)
/// for unlisted relays, missing relay lists, anonymous challenges, or accounts with no available
/// signer.
pub struct AcceptUserRelays {
    observations: FavaObservations,
    session: Live<Option<Session>>,
}

impl AcceptUserRelays {
    /// Prepares an [`AcceptUserRelays`] policy recipe for
    /// [`FavaBuilder::auth_policies`](crate::FavaBuilder::auth_policies).
    pub fn prepare() -> PreparedAuthPolicy {
        PreparedAuthPolicy::new(|ctx| Self {
            observations: ctx.observations(),
            session: ctx.session(),
        })
    }
}

impl AuthenticationPolicy for AcceptUserRelays {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let observations = self.observations.clone();
        let session = self.session.clone();
        Box::pin(async move {
            let account = challenge.account?;
            let signer = challenge.signer.or_else(|| {
                let current = session.snapshot();
                match current.as_ref() {
                    Some(Session::Signer(signer)) if signer.public_key() == account => {
                        Some(Arc::clone(signer))
                    }
                    _ => None,
                }
            })?;
            let events = observations
                .query(
                    &[FilterSnapshot::new()
                        .kind(KIND_RELAY_LIST)
                        .author(account)],
                    None,
                )
                .ok()?;
            let relay_list = events.first()?;
            if relay_list_contains(relay_list, &challenge.relay) {
                Some(AuthenticationDecision::Authenticate { signer })
            } else {
                None
            }
        })
    }
}

/// Reads one NIP-65 `r` tag (`["r", url]`, `["r", url, "read"]`, or `["r", url, "write"]`) and
/// canonicalizes its relay URL.
fn nip65_relay_url(tag: &Tag) -> Option<RelayUrl> {
    let [name, url, rest @ ..] = tag.as_slice() else {
        return None;
    };
    if name != "r" {
        return None;
    }
    match rest.first().map(String::as_str) {
        None | Some("read" | "write") => RelayUrl::parse(url).ok(),
        Some(_) => None,
    }
}

fn relay_list_contains(event: &Event, relay: &RelayUrl) -> bool {
    event
        .tags
        .iter()
        .filter_map(nip65_relay_url)
        .any(|listed| &listed == relay)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use fava_event_builder::EventBuilder;
    use fava_event_model::{EventChange, EventWithRelays};
    use fava_event_store::{EventCache, EventStore};
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_live::Value;
    use fava_primitives::Timestamp;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::Decline;
    use fava_relay_pools::FavaRelayPools;
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    use super::*;
    use crate::Fava;

    struct EmptyStore;
    impl PublicationStore for EmptyStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(Vec::new())
        }
        fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
            Ok(())
        }
    }

    fn tag(values: &[&str]) -> Tag {
        Tag::parse(values.iter().copied()).unwrap()
    }

    fn seed_event(cache: &EventStore<MemoryStoreBackend>, event: Event) {
        cache.write(&EventChange {
            event: Some(EventWithRelays {
                event: Arc::new(event),
                relays: std::collections::BTreeSet::new(),
            }),
            intended_relays: std::collections::BTreeSet::new(),
            intended_relays_changed: false,
            superseded: false,
            replaces: Vec::new(),
            deletes: Vec::new(),
            mark_deleted: Vec::new(),
        });
    }

    #[test]
    fn nip65_relay_url_accepts_unmarked_read_and_write_and_canonicalizes() {
        let canonical = RelayUrl::parse("wss://relay.example").unwrap();
        assert_eq!(
            nip65_relay_url(&tag(&["r", "wss://RELAY.EXAMPLE/"])),
            Some(canonical.clone())
        );
        assert_eq!(
            nip65_relay_url(&tag(&["r", "wss://relay.example", "read"])),
            Some(canonical.clone())
        );
        assert_eq!(
            nip65_relay_url(&tag(&["r", "wss://relay.example", "write"])),
            Some(canonical)
        );
    }

    #[test]
    fn nip65_relay_url_skips_non_r_tags_bad_urls_and_unknown_markers() {
        assert_eq!(nip65_relay_url(&tag(&["p", "wss://relay.example"])), None);
        assert_eq!(nip65_relay_url(&tag(&["R", "wss://relay.example"])), None);
        assert_eq!(nip65_relay_url(&tag(&["r", "not a url"])), None);
        assert_eq!(
            nip65_relay_url(&tag(&["r", "wss://relay.example", "both"])),
            None
        );
        assert_eq!(
            nip65_relay_url(&tag(&["r", "wss://relay.example", ""])),
            None
        );
    }

    fn auth_context(cache: Arc<dyn EventCache>) -> (AuthContext, Value<Option<Session>>) {
        let events = FavaEvents::new(cache);
        let observations = FavaObservations::new(events.clone());
        let session = Value::new(None);
        (AuthContext::new(events, observations, session.live()), session)
    }

    #[tokio::test]
    async fn accept_user_relays_creates_no_reference_cycle_on_fava_drop() {
        let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(100).unwrap(),
        )));
        let fava = Fava::builder(
            EmptyStore,
            Arc::clone(&cache) as Arc<dyn EventCache>,
            FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .auth_policies([AcceptUserRelays::prepare()])
        .build()
        .unwrap();

        let weak_inner = Arc::downgrade(&fava.inner);
        drop(fava);

        assert!(
            weak_inner.upgrade().is_none(),
            "AcceptUserRelays must not keep Fava::inner alive"
        );
    }

    #[tokio::test]
    async fn accept_user_relays_resolves_logged_in_signer_only_for_matching_account() {
        let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(100).unwrap(),
        )));
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let relay = RelayUrl::parse("wss://user-relay.example").unwrap();

        let relay_list = alice
            .sign(
                EventBuilder::new()
                    .kind(KIND_RELAY_LIST)
                    .created_at(Timestamp::from_secs(10))
                    .tag(tag(&["r", "wss://USER-RELAY.EXAMPLE/", "write"]))
                    .finalize(alice.public_key())
                    .unwrap(),
            )
            .await;
        seed_event(&cache, relay_list);

        let (ctx, session) = auth_context(Arc::clone(&cache) as Arc<dyn EventCache>);
        assert_eq!(
            ctx.events()
                .query(
                    &[FilterSnapshot::new()
                        .kind(KIND_RELAY_LIST)
                        .author(alice.public_key())],
                    None,
                )
                .unwrap()
                .len(),
            1
        );
        let policy = (AcceptUserRelays::prepare().0)(&ctx);

        let challenge = || AuthenticationChallenge {
            relay: relay.clone(),
            challenge: "c".into(),
            account: Some(alice.public_key()),
            signer: None,
        };

        // Logged out: no signer available -> falls through.
        assert!(policy.decide(challenge()).await.is_none());

        // Read-only session for Alice: no signer -> falls through.
        session.set(Some(Session::from(alice.public_key()))).unwrap();
        assert!(policy.decide(challenge()).await.is_none());

        // Logged in as Bob (different account): does not substitute Bob's signer.
        session.set(Some(Session::from(bob.signer()))).unwrap();
        assert!(policy.decide(challenge()).await.is_none());

        // Logged in as Alice with signer: resolves Alice's signer and authenticates.
        session.set(Some(Session::from(alice.signer()))).unwrap();
        match policy.decide(challenge()).await {
            Some(AuthenticationDecision::Authenticate { signer }) => {
                assert_eq!(signer.public_key(), alice.public_key());
            }
            other => panic!("expected Authenticate for Alice, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn prepared_auth_policy_from_concrete_and_from_arc_reusable_across_instances() {
        let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(100).unwrap(),
        )));
        let (ctx, _session) = auth_context(cache);

        let from_concrete = PreparedAuthPolicy::from(Decline);
        let shared: Arc<dyn AuthenticationPolicy> = Arc::new(Decline);
        let from_arc = PreparedAuthPolicy::from_arc(shared);

        let challenge = AuthenticationChallenge {
            relay: RelayUrl::parse("wss://r.example").unwrap(),
            challenge: "x".into(),
            account: None,
            signer: None,
        };
        assert!(matches!(
            (from_concrete.0)(&ctx).decide(challenge.clone()).await,
            Some(AuthenticationDecision::Decline)
        ));
        assert!(matches!(
            (from_arc.0)(&ctx).decide(challenge).await,
            Some(AuthenticationDecision::Decline)
        ));
    }
}
