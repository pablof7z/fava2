//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! `Fava`, a `Filter` and the subscribe and publish builders are objects. A builder step returns a
//! changed copy (`Arc<Self> -> Arc<Self>`). A subscribe builder is never started from Swift: its
//! events reach Swift through `fava-feed`'s `Feed`, which takes it unstarted, and there is no
//! callback on it.
//!
//! The module is public for the shared types another crate's projection must name
//! ([`PublicKeyValues`], [`PublicKeyQuery`], [`LiveCurrentPubkey`], [`LiveBackfill`],
//! [`LiveRelayRequests`]); the exported items stay private to it.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use fava_event_builder::{EventBuilder, Publishable};
use fava_event_store::{AnyEventCache, EventCache};
use fava_primitives::{Coordinate, EventId, PublicKey, RelayUrl, Timestamp};
use fava_publications::{
    AnyPublicationStore, PublicationId, PublicationState, PublicationStore, PublishError,
    StoreFailure,
};
use fava_relay::Relay;
use fava_relay_pools::FavaRelayPoolsBuilder;
use fava_scope::Session;
pub use fava_subscriptions::uniffi::{LiveBackfill, LiveRelayRequests};

use crate::filter::FieldValue;
use crate::{
    AcceptUserRelays, Decline, Fava, FavaBuilder, Filter, LiveQuery, PreparedAuthPolicy,
    PreparedRouter, PublishBuilder, Signing, SigningStatus, SubscribeBuilder, Values,
};

fava_uniffi::live!(
    /// The logged-in key, live: `nil` when nobody is logged in.
    pub LiveCurrentPubkey, Option<PublicKey>
);

fava_uniffi::live!(
    /// Whether the logged-in session can sign, live: `false` when logged out or read-only.
    LiveCanSign, copy bool
);

fava_uniffi::live!(
    /// How many REQs are open across the relays, live.
    LiveOpenRequests, copy u64
);

fava_uniffi::live!(
    /// A publication's state, live.
    LivePublication, PublicationState
);

fava_uniffi::live!(
    /// Signing progress, live.
    LiveSigningStatus, clone SigningStatus
);

#[fava_uniffi::export]
impl Signing {
    #[uniffi::method(name = "status")]
    fn uniffi_status(&self) -> Arc<LiveSigningStatus> {
        LiveSigningStatus::new(self.status())
    }
}

/// A set of public keys that changes when the keys it is read from change: what `fava-follows`'
/// `follows` gives. It is the `LiveQuery<PublicKey>` of Rust, which is generic and so cannot be
/// exported itself.
#[derive(uniffi::Object)]
pub struct PublicKeyQuery {
    query: LiveQuery<PublicKey>,
}

impl PublicKeyQuery {
    /// Wraps the query for the foreign side.
    pub fn new(query: LiveQuery<PublicKey>) -> Arc<Self> {
        Arc::new(Self { query })
    }
}

/// The values of a filter field that holds public keys: fixed keys, the logged-in key as it
/// changes, or the keys a query reads.
///
/// It is `Values<PublicKey>` as Rust's `impl Values<PublicKey>` parameters take it, so the
/// functions that project one (`Filter::authors`, `fava-follows`' `follows`) pass it on.
#[derive(uniffi::Enum)]
pub enum PublicKeyValues {
    Keys(Vec<PublicKey>),
    Live(Arc<LiveCurrentPubkey>),
    Query(Arc<PublicKeyQuery>),
}

impl Values<PublicKey> for PublicKeyValues {
    fn into_field(self) -> FieldValue<PublicKey> {
        match self {
            Self::Keys(keys) => keys.into_field(),
            Self::Live(live) => live.live.clone().into_field(),
            Self::Query(query) => query.query.clone().into_field(),
        }
    }
}

#[fava_uniffi::export]
impl FavaBuilder {
    /// Begins configuring a `Fava` instance over `publication_store`, `event_cache` and `pool`.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(
        publication_store: Arc<dyn AnyPublicationStore>,
        event_cache: Arc<dyn AnyEventCache>,
        pool: &Arc<FavaRelayPoolsBuilder>,
    ) -> Arc<Self> {
        let publication_store: Arc<dyn PublicationStore> = publication_store;
        let event_cache: Arc<dyn EventCache> = event_cache;
        Arc::new(Fava::builder(
            publication_store,
            event_cache,
            FavaRelayPoolsBuilder::clone(pool),
        ))
    }

    /// Sets the routers to install in the order given.
    #[uniffi::method(name = "routers")]
    fn uniffi_routers(&self, routers: Vec<Arc<PreparedRouter>>) -> Arc<Self> {
        Arc::new(
            self.clone()
                .routers(routers.iter().map(|router| PreparedRouter::clone(router))),
        )
    }

    /// Sets the ordered NIP-42 authentication policies to install before routers and restored
    /// publication delivery start.
    #[uniffi::method(name = "authPolicies")]
    fn uniffi_auth_policies(&self, policies: Vec<Arc<PreparedAuthPolicy>>) -> Arc<Self> {
        Arc::new(
            self.clone().auth_policies(
                policies
                    .iter()
                    .map(|policy| PreparedAuthPolicy::clone(policy)),
            ),
        )
    }

    /// Sets how many recent relay checks subscriptions remember (must be greater than zero).
    #[uniffi::method(name = "recentCheckCapacity")]
    fn uniffi_recent_check_capacity(&self, capacity: u64) -> Arc<Self> {
        let capacity = usize::try_from(capacity)
            .ok()
            .and_then(NonZeroUsize::new)
            .expect("recent_check_capacity must be greater than zero");
        Arc::new(self.clone().recent_check_capacity(capacity))
    }

    /// Assembles the owners behind reads, signing and publication.
    #[uniffi::method(name = "build")]
    fn uniffi_build(&self) -> Result<Arc<Fava>, Arc<StoreFailure>> {
        self.clone().build().map(Arc::new).map_err(Arc::new)
    }
}

#[fava_uniffi::export]
impl PreparedAuthPolicy {
    /// Automatically authenticates to relays listed in the acting account's NIP-65 kind `10002`
    /// relay list.
    #[uniffi::constructor(name = "acceptUserRelays")]
    fn uniffi_accept_user_relays() -> Arc<Self> {
        Arc::new(AcceptUserRelays::prepare())
    }

    /// Declines every NIP-42 authentication challenge.
    #[uniffi::constructor(name = "decline")]
    fn uniffi_decline() -> Arc<Self> {
        Arc::new(PreparedAuthPolicy::from(Decline))
    }
}

#[fava_uniffi::export]
impl Fava {
    /// Acts as `session` from now on.
    #[uniffi::method(name = "logIn")]
    fn uniffi_log_in(&self, session: &Arc<Session>) {
        self.log_in(Session::clone(session));
    }

    #[uniffi::method(name = "logOut")]
    fn uniffi_log_out(&self) {
        self.log_out();
    }

    /// Snapshots the active account so a multi-step operation can keep one author.
    #[uniffi::method(name = "activeSession")]
    fn uniffi_active_session(&self) -> Option<Arc<Session>> {
        self.active_session().map(Arc::new)
    }

    /// The logged-in key, live.
    #[uniffi::method(name = "currentPubkey")]
    fn uniffi_current_pubkey(&self) -> Arc<LiveCurrentPubkey> {
        LiveCurrentPubkey::new(self.current_pubkey())
    }

    /// Whether the logged-in session can sign, live.
    #[uniffi::method(name = "canSign")]
    fn uniffi_can_sign(&self) -> Arc<LiveCanSign> {
        LiveCanSign::new(self.can_sign())
    }

    /// How many REQs are open across the relays: `fava.pool().open_requests()`.
    #[uniffi::method(name = "openRequests")]
    fn uniffi_open_requests(&self) -> Arc<LiveOpenRequests> {
        LiveOpenRequests::new(self.pool().open_requests().map(|open| *open as u64))
    }

    /// The pooled relay for this URL and the current account. Opens no socket.
    #[uniffi::method(name = "relay")]
    fn uniffi_relay(&self, url: RelayUrl) -> Arc<Relay> {
        Arc::new(self.pool().relay(url, *self.current_pubkey().snapshot()))
    }

    /// Checks every pooled relay connection after system wake or network change:
    /// `fava.pool().check_connections()`.
    #[uniffi::method(name = "checkConnections")]
    fn uniffi_check_connections(&self) {
        self.check_connections();
    }

    /// Begins a live observation of `filters`.
    #[uniffi::method(name = "subscribe")]
    fn uniffi_subscribe(&self, filters: Vec<Arc<Filter>>) -> Arc<SubscribeBuilder> {
        let filters: Vec<Filter> = filters.iter().map(|filter| Filter::clone(filter)).collect();
        Arc::new(self.subscribe(filters))
    }

    /// Begins publishing `event`.
    #[uniffi::method(name = "publish")]
    fn uniffi_publish(&self, event: Publishable) -> Arc<PublishBuilder> {
        Arc::new(self.publish(event))
    }

    /// Starts signing a draft with the logged-in session without publishing it.
    #[uniffi::method(name = "startSigning")]
    fn uniffi_start_signing(&self, draft: &Arc<EventBuilder>) -> Arc<Signing> {
        Arc::new(self.start_signing(EventBuilder::clone(draft)))
    }

    /// The current state of a publication, by its id.
    #[uniffi::method(name = "publication")]
    fn uniffi_publication(&self, id: PublicationId) -> Option<Arc<LivePublication>> {
        self.publication(id).map(LivePublication::new)
    }

    /// Every currently retained publication (restored and in-session), ordered by id.
    #[uniffi::method(name = "publications")]
    fn uniffi_publications(&self) -> Vec<Arc<LivePublication>> {
        self.publications()
            .into_iter()
            .map(LivePublication::new)
            .collect()
    }

    /// Stops this publication's remaining delivery work, retaining its readable progress.
    #[uniffi::method(name = "stopPublication")]
    fn uniffi_stop_publication(&self, id: PublicationId) {
        self.stop_publication(id);
    }
}

#[fava_uniffi::export]
impl Filter {
    /// A filter that matches every event.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new() -> Arc<Self> {
        Arc::new(Self::new())
    }

    #[uniffi::method(name = "ids")]
    fn uniffi_ids(&self, ids: Vec<EventId>) -> Arc<Self> {
        Arc::new(self.ids(ids))
    }

    #[uniffi::method(name = "authors")]
    fn uniffi_authors(&self, authors: PublicKeyValues) -> Arc<Self> {
        Arc::new(self.authors(authors))
    }

    #[uniffi::method(name = "kinds")]
    fn uniffi_kinds(&self, kinds: Vec<u16>) -> Arc<Self> {
        Arc::new(self.kinds(kinds))
    }

    /// Requires an `e` tag with one of these event ids.
    #[uniffi::method(name = "events")]
    fn uniffi_events(&self, ids: Vec<EventId>) -> Arc<Self> {
        Arc::new(self.events(ids))
    }

    /// Requires a `p` tag with one of these public keys.
    #[uniffi::method(name = "pubkeys")]
    fn uniffi_pubkeys(&self, pubkeys: PublicKeyValues) -> Arc<Self> {
        Arc::new(self.pubkeys(pubkeys))
    }

    /// Requires a `t` tag with one of these values.
    #[uniffi::method(name = "hashtags")]
    fn uniffi_hashtags(&self, hashtags: Vec<String>) -> Arc<Self> {
        Arc::new(self.hashtags(hashtags))
    }

    /// Requires a `d` tag with one of these values.
    #[uniffi::method(name = "identifier")]
    fn uniffi_identifier(&self, identifier: Vec<String>) -> Arc<Self> {
        Arc::new(self.identifier(identifier))
    }

    /// Requires an `a` tag naming one of these coordinates.
    #[uniffi::method(name = "coordinates")]
    fn uniffi_coordinates(&self, coordinates: Vec<Coordinate>) -> Arc<Self> {
        Arc::new(self.coordinates(coordinates))
    }

    #[uniffi::method(name = "since")]
    fn uniffi_since(&self, since: Timestamp) -> Arc<Self> {
        Arc::new(self.since(since))
    }

    #[uniffi::method(name = "until")]
    fn uniffi_until(&self, until: Timestamp) -> Arc<Self> {
        Arc::new(self.until(until))
    }

    /// Number of events a relay returns, and the cache's backfill bound.
    #[uniffi::method(name = "limit")]
    fn uniffi_limit(&self, limit: u64) -> Arc<Self> {
        Arc::new(self.limit(limit as usize))
    }
}

#[fava_uniffi::export]
impl SubscribeBuilder {
    #[uniffi::method(name = "onRelays")]
    fn uniffi_on_relays(&self, relays: Vec<RelayUrl>) -> Arc<Self> {
        Arc::new(self.clone().on_relays(relays))
    }

    #[uniffi::method(name = "onlyOnRelays")]
    fn uniffi_only_on_relays(&self, relays: Vec<RelayUrl>) -> Arc<Self> {
        Arc::new(self.clone().only_on_relays(relays))
    }

    #[uniffi::method(name = "useRelays")]
    fn uniffi_use_relays(&self, use_relays: bool) -> Arc<Self> {
        Arc::new(self.clone().use_relays(use_relays))
    }

    #[uniffi::method(name = "withSession")]
    fn uniffi_with_session(&self, session: &Arc<Session>) -> Arc<Self> {
        Arc::new(self.clone().with_session(Session::clone(session)))
    }

    #[uniffi::method(name = "withFilters")]
    fn uniffi_with_filters(&self, filters: Vec<Arc<Filter>>) -> Arc<Self> {
        let filters: Vec<Filter> = filters.iter().map(|filter| Filter::clone(filter)).collect();
        Arc::new(self.clone().with_filters(filters))
    }

    #[uniffi::method(name = "acceptedStaleness")]
    fn uniffi_accepted_staleness(&self, staleness: Duration) -> Arc<Self> {
        Arc::new(self.clone().accepted_staleness(staleness))
    }

    #[uniffi::method(name = "withoutAcceptedStaleness")]
    fn uniffi_without_accepted_staleness(&self) -> Arc<Self> {
        Arc::new(self.clone().without_accepted_staleness())
    }

    #[uniffi::method(name = "groupable")]
    fn uniffi_groupable(&self, groupable: bool) -> Arc<Self> {
        Arc::new(self.clone().groupable(groupable))
    }

    #[uniffi::method(name = "closeOnEose")]
    fn uniffi_close_on_eose(&self) -> Arc<Self> {
        Arc::new(self.clone().close_on_eose())
    }

    #[uniffi::method(name = "skipCache")]
    fn uniffi_skip_cache(&self) -> Arc<Self> {
        Arc::new(self.clone().skip_cache())
    }
}

#[fava_uniffi::export]
impl PublishBuilder {
    #[uniffi::method(name = "onRelays")]
    fn uniffi_on_relays(&self, relays: Vec<RelayUrl>) -> Arc<Self> {
        Arc::new(self.clone().on_relays(relays))
    }

    #[uniffi::method(name = "onlyOnRelays")]
    fn uniffi_only_on_relays(&self, relays: Vec<RelayUrl>) -> Arc<Self> {
        Arc::new(self.clone().only_on_relays(relays))
    }

    #[uniffi::method(name = "useRelays")]
    fn uniffi_use_relays(&self, use_relays: bool) -> Arc<Self> {
        Arc::new(self.clone().use_relays(use_relays))
    }

    #[uniffi::method(name = "withSession")]
    fn uniffi_with_session(&self, session: &Arc<Session>) -> Arc<Self> {
        Arc::new(self.clone().with_session(Session::clone(session)))
    }

    /// Starts publishing; the publication's id reads its state (`Fava.publication`).
    #[uniffi::method(name = "start")]
    fn uniffi_start(&self) -> Result<PublicationId, PublishError> {
        self.clone().start()
    }
}

#[cfg(test)]
mod tests;
