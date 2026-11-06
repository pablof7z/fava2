//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! `Fava`, a `Filter`, the subscribe and publish builders and a `Subscription` are objects. A
//! builder step returns a changed copy (`Arc<Self> -> Arc<Self>`). A subscription's callbacks are
//! listeners the app implements (`ChangeListener` and the others): Rust calls one on the thread
//! that delivers the event and does not return to its work until the listener returns, as with the
//! closures of a Rust app, so a listener hands the change on and returns.

use std::sync::Arc;
use std::time::Duration;

use fava_event_builder::Publishable;
use fava_event_store::{AnyEventCache, EventCache};
use fava_observations::ObservationChange;
use fava_primitives::{Coordinate, Event, EventId, PublicKey, RelayUrl, Timestamp};
use fava_publications::{
    AnyPublicationStore, PublicationId, PublicationState, PublicationStore, PublishError,
    StoreFailure,
};
use fava_relay_pools::FavaRelayPoolsBuilder;
use fava_scope::Session;

use crate::{Fava, Filter, PreparedRouter, PublishBuilder, SubscribeBuilder, Subscription};

fava_uniffi::live!(
    /// The logged-in key, live: `nil` when nobody is logged in.
    LiveCurrentPubkey, Option<PublicKey>
);

fava_uniffi::live!(
    /// A publication's state, live.
    LivePublication, PublicationState
);

/// The values of a filter field that holds public keys: fixed keys, or the logged-in key as it
/// changes.
#[derive(uniffi::Enum)]
enum PublicKeyValues {
    Keys(Vec<PublicKey>),
    Live(Arc<LiveCurrentPubkey>),
}

/// Hears the events a subscription selects: the initial ones before `start` returns, later added
/// or updated events and removed ids afterwards, serialized (`SubscribeBuilder::on_change`).
#[uniffi::export(with_foreign)]
trait ChangeListener: Send + Sync {
    fn changed(&self, change: Arc<ObservationChange>);
}

/// Hears every verified `EVENT` frame on a subscription's requests, repeats included, with the
/// relay it came from (`SubscribeBuilder::on_event_seen`).
#[uniffi::export(with_foreign)]
trait EventSeenListener: Send + Sync {
    fn seen(&self, event: Arc<Event>, relay: RelayUrl);
}

/// Hears a relay's `EOSE` on one of a subscription's requests (`SubscribeBuilder::on_eose`).
#[uniffi::export(with_foreign)]
trait EoseListener: Send + Sync {
    fn eose(&self, subscription: Arc<Subscription>, relay: RelayUrl);
}

/// Hears a relay closing one of a subscription's requests, with its message
/// (`SubscribeBuilder::on_closed`).
#[uniffi::export(with_foreign)]
trait ClosedListener: Send + Sync {
    fn closed(&self, subscription: Arc<Subscription>, relay: RelayUrl, message: String);
}

/// Hears a relay that was wanted but not asked (`SubscribeBuilder::on_skipped`).
#[uniffi::export(with_foreign)]
trait SkippedListener: Send + Sync {
    fn skipped(&self, subscription: Arc<Subscription>, relay: RelayUrl);
}

#[fava_uniffi::export]
impl Fava {
    /// Assembles the owners behind reads, signing and publication.
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(
        publication_store: Arc<dyn AnyPublicationStore>,
        event_cache: Arc<dyn AnyEventCache>,
        pool: &Arc<FavaRelayPoolsBuilder>,
        routers: Vec<Arc<PreparedRouter>>,
    ) -> Result<Arc<Self>, Arc<StoreFailure>> {
        let publication_store: Arc<dyn PublicationStore> = publication_store;
        let event_cache: Arc<dyn EventCache> = event_cache;
        Self::new(
            publication_store,
            event_cache,
            FavaRelayPoolsBuilder::clone(pool),
            routers.iter().map(|router| PreparedRouter::clone(router)),
        )
        .map(Arc::new)
        .map_err(Arc::new)
    }

    /// Acts as `session` from now on.
    #[uniffi::method(name = "logIn")]
    fn uniffi_log_in(&self, session: &Arc<Session>) {
        self.log_in(Session::clone(session));
    }

    #[uniffi::method(name = "logOut")]
    fn uniffi_log_out(&self) {
        self.log_out();
    }

    /// The logged-in key, live.
    #[uniffi::method(name = "currentPubkey")]
    fn uniffi_current_pubkey(&self) -> Arc<LiveCurrentPubkey> {
        LiveCurrentPubkey::new(self.current_pubkey())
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

    /// The current state of a publication, by its id.
    #[uniffi::method(name = "publication")]
    fn uniffi_publication(&self, id: PublicationId) -> Option<Arc<LivePublication>> {
        self.publication(id).map(LivePublication::new)
    }

    /// Stops this publication's remaining delivery work, retaining its readable progress.
    #[uniffi::method(name = "stopPublication")]
    fn uniffi_stop_publication(&self, id: PublicationId) -> Result<(), Arc<StoreFailure>> {
        self.stop_publication(id).map_err(Arc::new)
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
        Arc::new(match authors {
            PublicKeyValues::Keys(keys) => self.authors(keys),
            PublicKeyValues::Live(live) => self.authors(live.live.clone()),
        })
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
        Arc::new(match pubkeys {
            PublicKeyValues::Keys(keys) => self.pubkeys(keys),
            PublicKeyValues::Live(live) => self.pubkeys(live.live.clone()),
        })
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

    #[uniffi::method(name = "onChange")]
    fn uniffi_on_change(&self, listener: Arc<dyn ChangeListener>) -> Arc<Self> {
        Arc::new(
            self.clone()
                .on_change(move |change| listener.changed(Arc::new(change))),
        )
    }

    #[uniffi::method(name = "onEventSeen")]
    fn uniffi_on_event_seen(&self, listener: Arc<dyn EventSeenListener>) -> Arc<Self> {
        Arc::new(
            self.clone()
                .on_event_seen(move |event, relay| listener.seen(Arc::clone(event), relay.clone())),
        )
    }

    #[uniffi::method(name = "onEose")]
    fn uniffi_on_eose(&self, listener: Arc<dyn EoseListener>) -> Arc<Self> {
        Arc::new(self.clone().on_eose(move |subscription, relay| {
            listener.eose(Arc::new(subscription.clone()), relay.clone());
        }))
    }

    #[uniffi::method(name = "onClosed")]
    fn uniffi_on_closed(&self, listener: Arc<dyn ClosedListener>) -> Arc<Self> {
        Arc::new(self.clone().on_closed(move |subscription, relay, message| {
            listener.closed(
                Arc::new(subscription.clone()),
                relay.clone(),
                message.to_owned(),
            );
        }))
    }

    #[uniffi::method(name = "onSkipped")]
    fn uniffi_on_skipped(&self, listener: Arc<dyn SkippedListener>) -> Arc<Self> {
        Arc::new(self.clone().on_skipped(move |subscription, relay| {
            listener.skipped(Arc::new(subscription.clone()), relay.clone());
        }))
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

    #[uniffi::method(name = "skipCache")]
    fn uniffi_skip_cache(&self) -> Arc<Self> {
        Arc::new(self.clone().skip_cache())
    }

    /// Opens the observation and the relay demand.
    #[uniffi::method(name = "start")]
    fn uniffi_start(&self) -> Arc<Subscription> {
        Arc::new(self.clone().start())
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

#[fava_uniffi::export]
impl Subscription {
    /// Releases this subscription's relay demand now.
    #[uniffi::method(name = "close")]
    fn uniffi_close(&self) {
        self.close();
    }

    /// Ends the subscription entirely.
    #[uniffi::method(name = "stop")]
    fn uniffi_stop(&self) {
        self.stop();
    }
}
