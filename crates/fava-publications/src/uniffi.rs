//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! A [`PublicationState`] is an object whose [`PublicationRecord`] Swift reads one field at a
//! time. What an app shows of the signature and of each relay is Rust's text (`signature`,
//! `deliveries`); a failed `publish` throws [`PublishError`].

use std::sync::Arc;

use fava_primitives::{Event, PublicKey, RelayUrl};

use crate::{PublicationId, PublicationRecord, PublicationState, PublicationStore, StoreFailure};

fava_uniffi::by_value!(PublicationId);

/// A publication store Swift can hold: a Rust store that its crate hands out as an
/// `Arc<dyn AnyPublicationStore>`.
///
/// A store crate implements it with an empty `impl AnyPublicationStore for MyStore {}`; the store
/// behind it is the one `PublicationStore` implementation, and Swift calls nothing on it.
#[uniffi::export]
pub trait AnyPublicationStore: PublicationStore {}

/// One relay of a publication with the line to show for it: the relay's answer as Rust displays
/// it, or `waiting`.
#[derive(uniffi::Record)]
struct DeliveryToRelay {
    relay: RelayUrl,
    status: String,
}

#[fava_uniffi::export]
impl StoreFailure {
    #[uniffi::method(name = "description")]
    fn uniffi_description(&self) -> String {
        self.to_string()
    }
}

#[fava_uniffi::export]
impl PublicationRecord {
    #[uniffi::method(name = "id")]
    fn uniffi_id(&self) -> PublicationId {
        self.id
    }

    /// The event itself. Unsigned until a signer signs it during delivery.
    #[uniffi::method(name = "event")]
    fn uniffi_event(&self) -> Arc<Event> {
        Arc::clone(&self.event)
    }

    /// The key of the session that published this event.
    #[uniffi::method(name = "session")]
    fn uniffi_session(&self) -> Option<PublicKey> {
        self.session
    }

    /// Each relay of this publication once, with its answer, `gave up`, or `waiting`.
    #[uniffi::method(name = "deliveries")]
    fn uniffi_deliveries(&self) -> Vec<DeliveryToRelay> {
        self.deliveries()
            .into_iter()
            .map(|delivery| DeliveryToRelay {
                status: delivery.status(),
                relay: delivery.relay,
            })
            .collect()
    }

    #[uniffi::method(name = "routingFinished")]
    fn uniffi_routing_finished(&self) -> bool {
        self.routing_finished
    }

    #[uniffi::method(name = "stopped")]
    fn uniffi_stopped(&self) -> bool {
        self.stopped
    }

    #[uniffi::method(name = "isTerminal")]
    fn uniffi_is_terminal(&self) -> bool {
        self.is_terminal()
    }

    #[uniffi::method(name = "acceptedRelays")]
    fn uniffi_accepted_relays(&self) -> Vec<RelayUrl> {
        self.accepted_relays().into_iter().collect()
    }

    #[uniffi::method(name = "unansweredRelays")]
    fn uniffi_unanswered_relays(&self) -> Vec<RelayUrl> {
        self.unanswered_relays().cloned().collect()
    }

    #[uniffi::method(name = "gaveUpRelays")]
    fn uniffi_gave_up_relays(&self) -> Vec<RelayUrl> {
        self.gave_up.iter().cloned().collect()
    }
}

#[fava_uniffi::export]
impl PublicationState {
    /// The complete publication record.
    #[uniffi::method(name = "record")]
    fn uniffi_record(&self) -> Arc<PublicationRecord> {
        Arc::new(self.record.clone())
    }

    /// The signature in hex, why signing failed, or `waiting for the signer`.
    #[uniffi::method(name = "signature")]
    fn uniffi_signature(&self) -> String {
        self.signature_state().to_string()
    }
}
