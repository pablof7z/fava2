//! Shared relay identity and reuse.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_model::EventInput;
use fava_live::{Live, Value};
use fava_primitives::{PublicKey, RelayUrl};
use fava_relay::{AuthenticationPolicy, Connection, Relay, RelayAccountMatch, Transport};

#[cfg(feature = "uniffi")]
mod uniffi;

/// Pools single-socket [`Relay`] instances per URL, shared by clones.
#[derive(Clone)]
pub struct FavaRelayPools {
    inner: Arc<Inner>,
}

struct Inner {
    transport: Arc<dyn Transport>,
    input: EventInput,
    req_debounce: Duration,
    auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>,
    /// Authoritative per-URL list of pooled relays (each entry retains at least one relay once
    /// created). Also serializes selection, creation, pruning, and snapshot publication.
    by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>,
    /// Public live flat snapshot ordered by `(url, creation_order)`.
    relays: Value<Arc<[Relay]>>,
}

/// A pool's configuration, completed by [`build`](Self::build) when `Fava::builder` assembles. It
/// holds the transport and the setup choices, and nothing else.
///
/// ```text
/// let pool = FavaRelayPools::builder(transport).req_debounce(Duration::from_secs(60));
/// ```
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct FavaRelayPoolsBuilder {
    transport: Arc<dyn Transport>,
    req_debounce: Duration,
    auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>,
}

impl FavaRelayPoolsBuilder {
    /// How long each relay holds new subscriptions for others to join before it writes them
    /// (default [`fava_relay::DEFAULT_REQ_DEBOUNCE`], 5 ms). The first waiting subscription sets
    /// the deadline. Zero writes at once; any larger value, such as a minute, delays every new
    /// subscription's `REQ` that long.
    #[must_use]
    pub fn req_debounce(mut self, req_debounce: Duration) -> Self {
        self.req_debounce = req_debounce;
        self
    }

    /// Sets the ordered NIP-42 authentication policy chain used by every [`Relay`] created by
    /// this pool (default empty chain, which declines every challenge).
    #[must_use]
    pub fn auth_policies(
        mut self,
        policies: impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>,
    ) -> Self {
        self.auth_policies = policies.into();
        self
    }

    /// Completes the pool with the event input of the `Fava` being assembled. Each relay applies
    /// its `EOSE` through `input.settled`, after the events it sent before it.
    pub fn build(self, input: EventInput) -> FavaRelayPools {
        FavaRelayPools {
            inner: Arc::new(Inner {
                transport: self.transport,
                input,
                req_debounce: self.req_debounce,
                auth_policies: self.auth_policies,
                by_url: Mutex::new(BTreeMap::new()),
                relays: Value::new(Arc::from([])),
            }),
        }
    }
}

fn is_prunable_idle(relay: &Relay) -> bool {
    *relay.connection().snapshot() == Connection::Disconnected && relay.is_idle()
}

fn prune_redundant_idle(relays: &mut Vec<Relay>) {
    if relays.len() <= 1 {
        return;
    }
    let has_active = relays.iter().any(|relay| !is_prunable_idle(relay));
    let mut kept_fallback = false;
    relays.retain(|relay| {
        if !is_prunable_idle(relay) {
            true
        } else if !has_active && !kept_fallback {
            kept_fallback = true;
            true
        } else {
            false
        }
    });
}

impl FavaRelayPools {
    /// Begins a pool over `transport`, which supplies every relay's connection. `Fava::builder` takes
    /// the builder and completes it.
    pub fn builder(transport: Arc<dyn Transport>) -> FavaRelayPoolsBuilder {
        FavaRelayPoolsBuilder {
            transport,
            req_debounce: fava_relay::DEFAULT_REQ_DEBOUNCE,
            auth_policies: Arc::from([]),
        }
    }

    /// Flat live list of all pooled `Relay` handles ordered by `(url, creation_order)`.
    /// Reading it creates nothing and opens no connection.
    pub fn relays(&self) -> Live<Arc<[Relay]>> {
        self.inner.relays.live()
    }

    /// Prompts every existing pooled relay to check its connection ([`Relay::check_connection`]).
    /// Lock-free snapshot traversal; creates no relays and no connection demand.
    pub fn check_connections(&self) {
        let relays = self.inner.relays.snapshot();
        for relay in relays.iter() {
            relay.check_connection();
        }
    }

    /// How many REQs are open across every relay of this pool, live: the sum of each relay's
    /// [`Relay::subscriptions`], including relays created later. Reading it creates no demand.
    pub fn open_requests(&self) -> Live<usize> {
        self.inner
            .relays
            .live()
            .map(|relays| relays.iter().map(Relay::subscriptions).collect::<Vec<_>>())
            .all()
            .map(|lists| lists.iter().map(|list| list.len()).sum())
    }

    /// Selects or creates a single-socket [`Relay`] for `(url, account)`:
    /// 1. Prunes redundant extra `Disconnected` + `is_idle()` relays for `url`, always retaining
    ///    at least one `Relay` per known URL.
    /// 2. If `account` is `Some`, returns the first `Relay` for `url` whose
    ///    [`Relay::account_match`] is [`RelayAccountMatch::ExactAccount`].
    /// 3. Otherwise returns the first `Relay` for `url` whose [`Relay::account_match`] is
    ///    [`RelayAccountMatch::Unattributed`].
    /// 4. Otherwise creates, stores, publishes, and returns a new unauthenticated `Relay`.
    ///
    /// Creation requires a Tokio runtime; requests and sends own connection demand.
    pub fn relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay {
        let mut by_url = self.inner.by_url.lock().expect("relay pool lock poisoned");

        let mut changed = false;
        let selected = {
            let list = by_url.entry(url.clone()).or_default();

            let matched_index = account
                .and_then(|_| {
                    list.iter().position(|relay| {
                        relay.account_match(account) == RelayAccountMatch::ExactAccount
                    })
                })
                .or_else(|| {
                    list.iter().position(|relay| {
                        relay.account_match(account) == RelayAccountMatch::Unattributed
                    })
                });

            match matched_index {
                Some(selected_index) => {
                    let selected = list[selected_index].clone();
                    let before = list.len();
                    let mut idx = 0;
                    list.retain(|relay| {
                        let keep = idx == selected_index || !is_prunable_idle(relay);
                        idx += 1;
                        keep
                    });
                    if list.len() != before {
                        changed = true;
                    }
                    selected
                }
                None => {
                    prune_redundant_idle(list);
                    let relay = Relay::builder(
                        url,
                        Arc::clone(&self.inner.transport),
                        self.inner.input.clone(),
                    )
                    .req_debounce(self.inner.req_debounce)
                    .auth_policies(Arc::clone(&self.inner.auth_policies))
                    .build();
                    list.push(relay.clone());
                    changed = true;
                    relay
                }
            }
        };

        let notification = if changed {
            let snapshot: Arc<[Relay]> = by_url
                .values()
                .flat_map(|relays| relays.iter().cloned())
                .collect::<Vec<_>>()
                .into();
            self.inner.relays.set_notify_later(snapshot).ok()
        } else {
            None
        };
        drop(by_url);
        if let Some(notification) = notification {
            notification.notify();
        }

        selected
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use fava_primitives::FilterSnapshot;
    use fava_relay::{RelayAuthState, ReqOptions, ReqState};
    use fava_transport_mock::MockTransport;
    use tokio::time::timeout;

    fn account(id: u8) -> PublicKey {
        PublicKey::from_byte_array([id; 32])
    }

    fn registry_with_transport() -> (FavaRelayPools, MockTransport) {
        let transport = MockTransport::new();
        let pools = FavaRelayPools::builder(Arc::new(transport.clone())).build(EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        });
        (pools, transport)
    }

    fn registry() -> FavaRelayPools {
        registry_with_transport().0
    }

    fn filters(kind: u16) -> Vec<FilterSnapshot> {
        vec![FilterSnapshot::new().kind(kind)]
    }

    fn ungrouped() -> ReqOptions {
        ReqOptions {
            groupable: false,
            ..Default::default()
        }
    }

    async fn wait_for_connection(relay: &Relay, expected: Connection) {
        let mut state = relay.connection();
        timeout(Duration::from_secs(2), async {
            while *state.snapshot() != expected {
                state.changed().await.unwrap();
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "relay did not reach {expected:?}; current {:?}",
                *state.snapshot()
            )
        });
    }

    async fn wait_for_req_active(req: &fava_relay::Req) {
        let mut progress = req.progress();
        timeout(Duration::from_secs(2), async {
            while progress.snapshot().state != ReqState::Active {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "req did not reach Active; current {:?}",
                progress.snapshot().state
            )
        });
    }

    #[tokio::test]
    async fn clones_reuse_a_url_across_idle_periods() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let relay = pools.relay(url.clone(), None);
        let state = relay.connection();
        drop(relay);
        tokio::task::yield_now().await;

        let reused = pools.clone().relay(url, None);
        assert!(state.ptr_eq(&reused.connection()));
        assert_eq!(*state.snapshot(), Connection::Disconnected);
    }

    #[tokio::test]
    async fn relays_lists_created_relays_and_reading_creates_none() {
        let pools = registry();
        let mut relays = pools.relays();
        assert!(relays.snapshot().is_empty());

        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let first = pools.relay(url.clone(), None);
        relays.changed().await.unwrap();
        assert_eq!(
            relays
                .snapshot()
                .iter()
                .map(|relay| relay.url().clone())
                .collect::<Vec<_>>(),
            vec![url.clone()]
        );

        // A repeat lookup and a read publish nothing new.
        let again = pools.clone().relay(url.clone(), Some(account(1)));
        assert!(first.connection().ptr_eq(&again.connection()));
        let revision = relays.revision();
        let _ = pools.relays().snapshot();
        assert_eq!(relays.revision(), revision);
    }

    #[tokio::test]
    async fn open_requests_counts_the_reqs_of_every_relay_and_falls_when_they_close() {
        let transport = MockTransport::new();
        transport.silent(true);
        let pools = FavaRelayPools::builder(Arc::new(transport)).build(EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        });
        let open = pools.open_requests();
        assert_eq!(*open.snapshot(), 0);

        let first = pools.relay(RelayUrl::parse("wss://a.example").unwrap(), None);
        let second = pools.relay(RelayUrl::parse("wss://b.example").unwrap(), None);
        let a = first.request(filters(1), ungrouped());
        let a_too = first.request(filters(2), ungrouped());
        let b = second.request(filters(1), ungrouped());
        assert_eq!(*open.snapshot(), 3);

        drop((a, b));
        drop(a_too);
        tokio::task::yield_now().await;
        assert_eq!(*open.snapshot(), 0);
    }

    #[tokio::test]
    async fn relays_keeps_a_relay_after_every_handle_is_dropped() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        drop(pools.relay(url.clone(), None));
        tokio::task::yield_now().await;
        assert!(
            pools
                .relays()
                .snapshot()
                .iter()
                .any(|relay| relay.url() == &url)
        );
    }

    #[tokio::test]
    async fn urls_and_registries_have_distinct_identity() {
        let pools = registry();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let state = pools.relay(url.clone(), None).connection();

        assert!(
            !state.ptr_eq(
                &pools
                    .relay(RelayUrl::parse("wss://other.example").unwrap(), None)
                    .connection()
            )
        );
        assert!(!state.ptr_eq(&registry().relay(url, None).connection()));
    }

    #[tokio::test]
    async fn five_unauthenticated_accounts_and_anonymous_share_one_relay_and_socket() {
        let (pools, transport) = registry_with_transport();
        let url = RelayUrl::parse("wss://relay.example").unwrap();

        let first = pools.relay(url.clone(), Some(account(1)));
        let handles: Vec<Relay> = (2..=5)
            .map(|id| pools.relay(url.clone(), Some(account(id))))
            .chain(std::iter::once(pools.relay(url.clone(), None)))
            .collect();

        for handle in &handles {
            assert!(first.connection().ptr_eq(&handle.connection()));
        }
        assert_eq!(pools.relays().snapshot().len(), 1);

        let req_a = first.request(filters(1), ungrouped());
        let req_b = handles[0].request(filters(2), ungrouped());
        wait_for_connection(&first, Connection::Connected).await;
        assert_eq!(transport.relay(&url).connects(), 1);
        assert_eq!(transport.relay(&url).sessions().len(), 1);

        drop((req_a, req_b));
        wait_for_connection(&first, Connection::Disconnected).await;
        assert_eq!(pools.relays().snapshot().len(), 1);

        // Known relay is retained and reused after idle disconnect.
        let after_idle = pools.relay(url, Some(account(3)));
        assert!(first.connection().ptr_eq(&after_idle.connection()));
        assert_eq!(pools.relays().snapshot().len(), 1);
    }

    #[tokio::test]
    async fn in_place_attribution_splits_new_work_and_runs_concurrent_sockets() {
        let (pools, transport) = registry_with_transport();
        transport.silent(true);
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let alice = account(1);
        let bob = account(2);
        let charlie = account(3);

        let open = pools.open_requests();

        let relay1 = pools.relay(url.clone(), Some(alice));
        let alice_req_1 = relay1.request(filters(1), ungrouped());
        wait_for_connection(&relay1, Connection::Connected).await;
        wait_for_req_active(&alice_req_1).await;
        assert_eq!(transport.relay(&url).sessions().len(), 1);
        assert_eq!(*open.snapshot(), 1);

        // Authenticating(bob) and Authenticated(bob) both attribute relay1 to Bob in place.
        relay1.set_authentication_for_test(RelayAuthState::Authenticating(bob));
        assert!(
            relay1
                .connection()
                .ptr_eq(&pools.relay(url.clone(), Some(bob)).connection())
        );

        relay1.set_authentication_for_test(RelayAuthState::Authenticated(bob));
        let bob_relay = pools.relay(url.clone(), Some(bob));
        assert!(relay1.connection().ptr_eq(&bob_relay.connection()));
        assert_eq!(pools.relays().snapshot().len(), 1);

        // Alice's existing REQ remains alive on relay1.
        assert_eq!(alice_req_1.progress().snapshot().state, ReqState::Active);
        assert_eq!(relay1.subscriptions().snapshot().len(), 1);

        // Alice's new lookup spawns relay2 (Unauthenticated).
        let relay2 = pools.relay(url.clone(), Some(alice));
        assert!(!relay1.connection().ptr_eq(&relay2.connection()));
        assert_eq!(
            *relay2.authentication().snapshot(),
            RelayAuthState::Unauthenticated
        );
        assert_eq!(pools.relays().snapshot().len(), 2);

        // Charlie and anonymous reuse relay2 without spawning a third relay.
        let charlie_relay = pools.relay(url.clone(), Some(charlie));
        let anon_relay = pools.relay(url.clone(), None);
        assert!(relay2.connection().ptr_eq(&charlie_relay.connection()));
        assert!(relay2.connection().ptr_eq(&anon_relay.connection()));
        assert_eq!(pools.relays().snapshot().len(), 2);

        // Opening work on relay2 brings up a second concurrent socket on the same URL.
        let alice_req_2 = relay2.request(filters(2), ungrouped());
        wait_for_connection(&relay2, Connection::Connected).await;
        wait_for_req_active(&alice_req_2).await;

        assert_eq!(*relay1.connection().snapshot(), Connection::Connected);
        assert_eq!(*relay2.connection().snapshot(), Connection::Connected);
        assert_eq!(transport.relay(&url).sessions().len(), 2);
        assert_eq!(transport.relay(&url).connects(), 2);
        assert_eq!(*open.snapshot(), 2);

        // Snapshot keeps deterministic (url, creation_order).
        let snapshot = pools.relays().snapshot();
        assert_eq!(snapshot.len(), 2);
        assert!(snapshot[0].connection().ptr_eq(&relay1.connection()));
        assert!(snapshot[1].connection().ptr_eq(&relay2.connection()));

        drop(alice_req_2);
        drop(alice_req_1);
    }

    #[tokio::test]
    async fn prunes_redundant_disconnected_idle_extras_while_retaining_at_least_one() {
        let (pools, _transport) = registry_with_transport();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let alice = account(1);
        let bob = account(2);

        let relay1 = pools.relay(url.clone(), Some(bob));
        let bob_req = relay1.request(filters(1), ungrouped());
        wait_for_connection(&relay1, Connection::Connected).await;
        relay1.set_authentication_for_test(RelayAuthState::Authenticated(bob));

        // Spawn relay2 for Alice, connect it, then let it go idle and disconnect.
        let relay2 = pools.relay(url.clone(), Some(alice));
        let alice_req = relay2.request(filters(2), ungrouped());
        wait_for_connection(&relay2, Connection::Connected).await;
        assert_eq!(pools.relays().snapshot().len(), 2);

        drop(alice_req);
        wait_for_connection(&relay2, Connection::Disconnected).await;
        assert!(relay2.is_idle());

        // Looking up Bob selects relay1 and prunes disconnected idle relay2.
        let reused_bob = pools.relay(url.clone(), Some(bob));
        assert!(relay1.connection().ptr_eq(&reused_bob.connection()));
        assert_eq!(pools.relays().snapshot().len(), 1);
        assert!(
            pools.relays().snapshot()[0]
                .connection()
                .ptr_eq(&relay1.connection())
        );

        // Spawn a fresh extra relay2, then disconnect BOTH relays and verify pruning keeps >= 1.
        let relay2_again = pools.relay(url.clone(), Some(alice));
        let alice_req_again = relay2_again.request(filters(3), ungrouped());
        wait_for_connection(&relay2_again, Connection::Connected).await;
        assert_eq!(pools.relays().snapshot().len(), 2);

        drop((bob_req, alice_req_again));
        wait_for_connection(&relay1, Connection::Disconnected).await;
        wait_for_connection(&relay2_again, Connection::Disconnected).await;
        assert_eq!(
            *relay1.authentication().snapshot(),
            RelayAuthState::Unauthenticated
        );

        let retained = pools.relay(url.clone(), Some(alice));
        assert!(relay1.connection().ptr_eq(&retained.connection()));
        assert_eq!(pools.relays().snapshot().len(), 1);

        // A further lookup on the sole idle relay never prunes below 1.
        let still_retained = pools.relay(url, None);
        assert!(relay1.connection().ptr_eq(&still_retained.connection()));
        assert_eq!(pools.relays().snapshot().len(), 1);
    }

    #[tokio::test]
    async fn relays_snapshot_is_ordered_by_url_then_creation_order() {
        let pools = registry();
        let url_a = RelayUrl::parse("wss://a.example").unwrap();
        let url_b = RelayUrl::parse("wss://b.example").unwrap();
        let alice = account(1);
        let bob = account(2);

        let b1 = pools.relay(url_b, None);
        let a1 = pools.relay(url_a.clone(), Some(bob));
        let a1_req = a1.request(filters(1), ungrouped());
        wait_for_connection(&a1, Connection::Connected).await;
        a1.set_authentication_for_test(RelayAuthState::Authenticated(bob));

        let a2 = pools.relay(url_a, Some(alice));

        let snapshot = pools.relays().snapshot();
        assert_eq!(snapshot.len(), 3);
        assert!(snapshot[0].connection().ptr_eq(&a1.connection()));
        assert!(snapshot[1].connection().ptr_eq(&a2.connection()));
        assert!(snapshot[2].connection().ptr_eq(&b1.connection()));

        drop(a1_req);
    }

    struct ApproveForAccount {
        account: PublicKey,
        signer: Arc<dyn fava_signer::Signer>,
    }

    impl AuthenticationPolicy for ApproveForAccount {
        fn decide(
            &self,
            challenge: fava_relay::AuthenticationChallenge,
        ) -> fava_relay::AuthenticationDecisionFuture {
            let expected = self.account;
            let signer = Arc::clone(&self.signer);
            Box::pin(async move {
                (challenge.account == Some(expected))
                    .then_some(fava_relay::AuthenticationDecision::Authenticate { signer })
            })
        }
    }

    async fn wait_for_auth_state(relay: &Relay, expected: &RelayAuthState) {
        let mut auth = relay.authentication();
        timeout(Duration::from_secs(2), async {
            while &*auth.snapshot() != expected {
                auth.changed().await.unwrap();
            }
        })
        .await
        .unwrap_or_else(|_| {
            panic!(
                "relay auth did not reach {expected:?}; current {:?}",
                *auth.snapshot()
            )
        });
    }

    #[tokio::test]
    async fn installed_auth_policy_authenticates_over_nip42_and_splits_pool_for_other_accounts() {
        use fava_primitives::KIND_AUTH;
        use fava_relay::RelayMessage;
        use fava_signer::Signer;
        use fava_test_support::TestAccount;

        let transport = MockTransport::new();
        let url = RelayUrl::parse("wss://auth.example").unwrap();
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let alice_pk = alice.public_key();
        let bob_pk = bob.public_key();
        let alice_signer: Arc<dyn Signer> = alice.signer();

        let policy: Arc<dyn AuthenticationPolicy> = Arc::new(ApproveForAccount {
            account: alice_pk,
            signer: Arc::clone(&alice_signer),
        });
        let pools = FavaRelayPools::builder(Arc::new(transport.clone()))
            .auth_policies(Arc::from([policy]))
            .build(EventInput {
                record: Arc::new(|_, _| {}),
                settled: Arc::new(|task| task()),
            });

        let relay1 = pools.relay(url.clone(), Some(alice_pk));
        let alice_req = relay1.request(filters(1), ungrouped().with_account(alice_pk));
        wait_for_connection(&relay1, Connection::Connected).await;
        wait_for_req_active(&alice_req).await;

        let sessions = transport.relay(&url).sessions();
        assert_eq!(sessions.len(), 1);
        sessions[0]
            .reply(RelayMessage::Auth {
                challenge: "pool-challenge".into(),
            })
            .await;

        wait_for_auth_state(&relay1, &RelayAuthState::Authenticated(alice_pk)).await;

        let auths = transport.auths();
        assert_eq!(auths.len(), 1);
        assert_eq!(auths[0].0, url);
        assert_eq!(auths[0].1.kind, KIND_AUTH);
        assert_eq!(auths[0].1.pubkey, alice_pk);
        assert!(auths[0].1.verify().is_ok());

        // Alice reuses the authenticated relay; Bob triggers pool-level splitting to a fresh relay.
        let alice_again = pools.relay(url.clone(), Some(alice_pk));
        assert!(relay1.connection().ptr_eq(&alice_again.connection()));

        let relay2 = pools.relay(url.clone(), Some(bob_pk));
        assert!(!relay1.connection().ptr_eq(&relay2.connection()));
        assert_eq!(
            *relay2.authentication().snapshot(),
            RelayAuthState::Unauthenticated
        );
        assert_eq!(pools.relays().snapshot().len(), 2);

        let bob_req = relay2.request(filters(2), ungrouped());
        wait_for_connection(&relay2, Connection::Connected).await;
        wait_for_req_active(&bob_req).await;
        assert_eq!(transport.relay(&url).sessions().len(), 2);
        assert_eq!(transport.relay(&url).connects(), 2);

        drop((bob_req, alice_req));
    }

    #[tokio::test(start_paused = true)]
    async fn check_connections_fans_out_across_mixed_states_and_split_sockets_without_creating_demand()
     {
        let (pools, transport) = registry_with_transport();
        transport.silent(true);

        let url_connected = RelayUrl::parse("wss://connected.example").unwrap();
        let url_retrying = RelayUrl::parse("wss://retrying.example").unwrap();
        let url_dialing = RelayUrl::parse("wss://dialing.example").unwrap();
        let url_idle = RelayUrl::parse("wss://idle.example").unwrap();

        // 1. Connected URL with TWO NIP-42 account-split sockets.
        let alice = account(1);
        let bob = account(2);
        let connected_1 = pools.relay(url_connected.clone(), Some(alice));
        let req_c1 = connected_1.request(filters(1), ungrouped());
        wait_for_connection(&connected_1, Connection::Connected).await;
        connected_1.set_authentication_for_test(RelayAuthState::Authenticated(alice));
        let connected_2 = pools.relay(url_connected.clone(), Some(bob));
        let req_c2 = connected_2.request(filters(2), ungrouped());
        wait_for_connection(&connected_2, Connection::Connected).await;
        assert_eq!(transport.relay(&url_connected).sessions().len(), 2);

        // 2. Retrying URL backed off in stepped mode.
        let mock_retrying = transport.relay(&url_retrying);
        mock_retrying.stepped(true);
        let retrying = pools.relay(url_retrying.clone(), None);
        let req_r = retrying.request(filters(1), ungrouped());
        mock_retrying.next_connect().await.refuse();
        wait_for_connection(&retrying, Connection::Retrying).await;
        assert_eq!(mock_retrying.connects(), 1);

        // 3. Connecting (in-flight dial) URL in stepped mode.
        let mock_dialing = transport.relay(&url_dialing);
        mock_dialing.stepped(true);
        let dialing = pools.relay(url_dialing.clone(), None);
        let req_d = dialing.request(filters(1), ungrouped());
        let in_flight = mock_dialing.next_connect().await;
        wait_for_connection(&dialing, Connection::Connecting).await;
        assert_eq!(mock_dialing.connects(), 1);

        // 4. Disconnected idle URL with no demand.
        let idle = pools.relay(url_idle.clone(), None);
        assert_eq!(*idle.connection().snapshot(), Connection::Disconnected);
        assert_eq!(pools.relays().snapshot().len(), 5);

        // Fan out check_connections().
        pools.check_connections();

        // Both split connected sockets received a liveness check.
        assert_eq!(transport.relay(&url_connected).liveness_checks(), 2);
        for session in transport.relay(&url_connected).sessions() {
            assert_eq!(session.liveness_checks(), 1);
        }

        // Retrying relay redialed immediately without waiting 200 ms.
        let retry_connect = timeout(Duration::from_millis(20), mock_retrying.next_connect())
            .await
            .expect("Retrying relay should dial immediately");
        assert_eq!(mock_retrying.connects(), 2);
        drop(retry_connect);

        // In-flight dial was left undisturbed.
        assert_eq!(mock_dialing.connects(), 1);
        assert_eq!(*dialing.connection().snapshot(), Connection::Connecting);
        drop(in_flight);

        // Disconnected relay stayed untouched with zero connects and zero new relays created.
        assert_eq!(transport.relay(&url_idle).connects(), 0);
        assert_eq!(*idle.connection().snapshot(), Connection::Disconnected);
        assert_eq!(pools.relays().snapshot().len(), 5);

        drop((req_c1, req_c2, req_r, req_d));
    }
}
