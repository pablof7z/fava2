//! How `fava-events` decides whether to check an arriving event. Today's policy: an event
//! shown by a relay is replaced by the signed copy of its id already held, if any; otherwise it
//! is checked once. An event with no relay source (the app's own) is not checked.

use fava_event_model::EventWithRelays;
use fava_primitives::{Event, VerifyError};
use std::sync::Arc;

/// The event `accept` continues with. `held` returns the copy of this id already held, in
/// memory or in the cache, and is asked only for an arrival with a relay source. A held signed
/// copy stands in for the arrival, whose body plays no part and keeps only its relays; any
/// other arrival is checked.
pub(crate) fn verify_event(
    arrival: EventWithRelays,
    held: impl FnOnce() -> Option<Arc<Event>>,
) -> Result<EventWithRelays, VerifyError> {
    if arrival.relays.is_empty() {
        return Ok(arrival);
    }
    if let Some(held) = held().filter(|held| held.sig.is_some()) {
        return Ok(EventWithRelays {
            event: held,
            relays: arrival.relays,
        });
    }
    arrival.event.verify()?;
    Ok(arrival)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_primitives::{Kind, RelayUrl, Signature};
    use fava_test_support::TestAccount;
    use std::collections::BTreeSet;

    async fn signed() -> Event {
        let account = TestAccount::new("verify");
        account
            .sign(
                EventBuilder::new()
                    .kind(Kind::TEXT_NOTE)
                    .content("hi")
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await
    }
    fn shown(event: Event, url: &str) -> EventWithRelays {
        EventWithRelays {
            event: Arc::new(event),
            relays: BTreeSet::from([RelayUrl::parse(url).unwrap()]),
        }
    }

    #[tokio::test]
    async fn unheld_relay_event_is_checked() {
        let mut event = signed().await;
        assert!(verify_event(shown(event.clone(), "wss://a.example"), || None).is_ok());
        event.sig = Some(Signature::from_byte_array([7; 64]));
        assert_eq!(
            verify_event(shown(event, "wss://a.example"), || None).unwrap_err(),
            VerifyError::Signature
        );
    }

    #[tokio::test]
    async fn held_signed_copy_replaces_the_arrival_body() {
        let good = Arc::new(signed().await);
        let mut forged = (*good).clone();
        forged.content = "forged".into();
        forged.sig = Some(Signature::from_byte_array([7; 64]));
        let accepted =
            verify_event(shown(forged, "wss://b.example"), || Some(Arc::clone(&good))).unwrap();
        assert!(Arc::ptr_eq(&accepted.event, &good));
        assert_eq!(accepted.relays.len(), 1);
    }

    #[tokio::test]
    async fn held_unsigned_copy_does_not_spare_the_check() {
        let mut unsigned = signed().await;
        unsigned.sig = None;
        let mut forged = unsigned.clone();
        forged.sig = Some(Signature::from_byte_array([7; 64]));
        assert_eq!(
            verify_event(shown(forged, "wss://b.example"), || Some(Arc::new(
                unsigned
            )))
            .unwrap_err(),
            VerifyError::Signature
        );
    }

    #[tokio::test]
    async fn local_event_is_neither_checked_nor_looked_up() {
        let mut event = signed().await;
        event.sig = Some(Signature::from_byte_array([7; 64]));
        let local = EventWithRelays {
            event: Arc::new(event),
            relays: BTreeSet::new(),
        };
        assert!(verify_event(local, || panic!("asked")).is_ok());
    }
}
