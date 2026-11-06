//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! A [`PublicationState`] is an object whose [`PublicationRecord`] Swift reads one field at a
//! time. A publication's signing failure and each relay's answer are state, as in Rust; a failed
//! `publish` throws [`PublishError`].

use std::sync::Arc;

use fava_primitives::{Event, PublicKey, RelayUrl};
use fava_signer::SignError;

use crate::{
    PublicationId, PublicationRecord, PublicationState, PublicationStore, RelayAnswer, StoreFailure,
};

fava_uniffi::by_value!(PublicationId);

/// A publication store Swift can hold: a Rust store that its crate hands out as an
/// `Arc<dyn AnyPublicationStore>`.
///
/// A store crate implements it with an empty `impl AnyPublicationStore for MyStore {}`; the store
/// behind it is the one `PublicationStore` implementation, and Swift calls nothing on it.
#[uniffi::export]
pub trait AnyPublicationStore: PublicationStore {}

/// One relay's first answer to a publication attempt.
#[derive(uniffi::Record)]
struct AnswerFromRelay {
    relay: RelayUrl,
    answer: RelayAnswer,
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

    /// Every relay this publication is intended to reach.
    #[uniffi::method(name = "targets")]
    fn uniffi_targets(&self) -> Vec<RelayUrl> {
        self.targets.iter().cloned().collect()
    }

    /// Each relay's first recorded answer.
    #[uniffi::method(name = "answers")]
    fn uniffi_answers(&self) -> Vec<AnswerFromRelay> {
        self.answers
            .iter()
            .map(|(relay, answer)| AnswerFromRelay {
                relay: relay.clone(),
                answer: answer.clone(),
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
}

#[fava_uniffi::export]
impl PublicationState {
    /// The complete publication record.
    #[uniffi::method(name = "record")]
    fn uniffi_record(&self) -> Arc<PublicationRecord> {
        Arc::new(self.record.clone())
    }

    /// Why this delivery attempt could not sign.
    #[uniffi::method(name = "signingError")]
    fn uniffi_signing_error(&self) -> Option<Arc<SignError>> {
        self.signing_error.clone().map(Arc::new)
    }
}
