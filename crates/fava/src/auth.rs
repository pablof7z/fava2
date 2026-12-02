//! NIP-42 authentication policy recipes and shipped policies for [`Fava`](crate::Fava).

use std::sync::{Arc, Weak};

use fava_primitives::{Event, FilterSnapshot, KIND_RELAY_LIST, RelayUrl, Tag};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy,
};
use fava_scope::Session;

use crate::{Fava, Inner};

/// What a prepared auth policy does for each `Fava`: build one policy bound to that `Fava`.
type BuildPolicy = Arc<dyn Fn(&Fava) -> Arc<dyn AuthenticationPolicy> + Send + Sync>;

/// An authentication policy whose construction waits for the [`Fava`] it is installed on.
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
    /// the [`Fava`] it will run on, once for each `Fava` this value is listed for.
    ///
    /// Policies that read from `Fava` should avoid keeping a strong `Fava` clone alive inside the
    /// installed policy (which is owned by `Fava`'s relay pool), or they will keep `Fava` alive
    /// past its last external handle.
    pub fn new<P: AuthenticationPolicy>(
        build: impl Fn(&Fava) -> P + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(move |fava| Arc::new(build(fava))))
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
/// Holds only a weak reference to `Fava`'s internals so installing it creates no reference cycle.
/// Matches any `r` tag that is unmarked, `read`, or `write` (canonicalized via [`RelayUrl::parse`])
/// and falls through (`None`) for unlisted relays, missing relay lists, anonymous challenges, or
/// accounts with no available signer.
pub struct AcceptUserRelays {
    inner: Weak<Inner>,
}

impl AcceptUserRelays {
    /// Prepares an [`AcceptUserRelays`] policy recipe for
    /// [`FavaBuilder::auth_policies`](crate::FavaBuilder::auth_policies).
    pub fn prepare() -> PreparedAuthPolicy {
        PreparedAuthPolicy::new(|fava| Self {
            inner: Arc::downgrade(&fava.inner),
        })
    }
}

impl AuthenticationPolicy for AcceptUserRelays {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let inner = self.inner.clone();
        Box::pin(async move {
            let inner = inner.upgrade()?;
            let account = challenge.account?;
            let signer = challenge.signer.or_else(|| {
                let session = inner.session.snapshot();
                match session.as_ref() {
                    Some(Session::Signer(signer)) if signer.public_key() == account => {
                        Some(Arc::clone(signer))
                    }
                    _ => None,
                }
            })?;
            let events = inner.observations.query(
                &[FilterSnapshot::new()
                    .kind(KIND_RELAY_LIST)
                    .author(account)],
                None,
            );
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

    use fava_event_builder::{Draft, EventBuilder};
    use fava_event_model::{EventChange, EventWithRelays};
    use fava_event_store::{EventCache, EventStore};
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_primitives::Timestamp;
    use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
    use fava_relay::Decline;
    use fava_relay_pools::FavaRelayPools;
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    use super::*;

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

    #[tokio::test]
    async fn accept_user_relays_creates_no_reference_cycle_and_returns_none_after_drop() {
        let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
            NonZeroUsize::new(100).unwrap(),
        )));
        let fava = Fava::builder(
            EmptyStore,
            cache,
            FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .auth_policies([AcceptUserRelays::prepare()])
        .build()
        .unwrap();

        let policy = (AcceptUserRelays::prepare().0)(&fava);
        let weak_inner = Arc::downgrade(&fava.inner);
        drop(fava);

        assert!(
            weak_inner.upgrade().is_none(),
            "AcceptUserRelays must not keep Fava::inner alive"
        );

        let alice = TestAccount::new("alice");
        let decision = policy
            .decide(AuthenticationChallenge {
                relay: RelayUrl::parse("wss://relay.example").unwrap(),
                challenge: "ch".into(),
                account: Some(alice.public_key()),
                signer: Some(alice.signer()),
            })
            .await;
        assert!(decision.is_none());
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

        let fava = Fava::builder(
            EmptyStore,
            Arc::clone(&cache) as Arc<dyn EventCache>,
            FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .build()
        .unwrap();
        let policy = (AcceptUserRelays::prepare().0)(&fava);

        let challenge = || AuthenticationChallenge {
            relay: relay.clone(),
            challenge: "c".into(),
            account: Some(alice.public_key()),
            signer: None,
        };

        // Logged out: no signer available -> falls through.
        assert!(policy.decide(challenge()).await.is_none());

        // Read-only session for Alice: no signer -> falls through.
        fava.log_in(alice.public_key());
        assert!(policy.decide(challenge()).await.is_none());

        // Logged in as Bob (different account): does not substitute Bob's signer.
        fava.log_in(bob.signer());
        assert!(policy.decide(challenge()).await.is_none());

        // Logged in as Alice with signer: resolves Alice's signer and authenticates.
        fava.log_in(alice.signer());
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
        let fava = Fava::builder(
            EmptyStore,
            cache,
            FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .build()
        .unwrap();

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
            (from_concrete.0)(&fava).decide(challenge.clone()).await,
            Some(AuthenticationDecision::Decline)
        ));
        assert!(matches!(
            (from_arc.0)(&fava).decide(challenge).await,
            Some(AuthenticationDecision::Decline)
        ));
    }
}
