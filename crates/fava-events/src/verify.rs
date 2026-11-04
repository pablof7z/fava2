//! How `fava-events` decides whether to check an arriving event. Today's policy: an event
//! shown by a relay whose signature equals that of the signed copy of its id already held is
//! replaced by that copy; with a different or no signature it is skipped; with no signed copy
//! held it is checked once. An event with no relay source (the app's own) is not checked.

use fava_event_model::EventWithRelays;
use fava_primitives::{Event, VerifyError};
use std::sync::Arc;

/// The event `accept` continues with. `held` returns the copy of this id already held, in
/// memory or in the cache, and is asked only for an arrival with a relay source. A held signed
/// copy stands in for the arrival only when the arrival's signature equals the held one; the
/// arrival's body then plays no part and keeps only its relays. A different or missing signature
/// is `VerifyError::Signature`. With no signed copy held, the arrival is checked.
pub(crate) fn verify_event(
    arrival: EventWithRelays,
    held: impl FnOnce() -> Option<Arc<Event>>,
) -> Result<EventWithRelays, VerifyError> {
    if arrival.relays.is_empty() {
        return Ok(arrival);
    }
    if let Some(held) = held().filter(|held| held.sig.is_some()) {
        if arrival.event.sig != held.sig {
            return Err(VerifyError::Signature);
        }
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
    use fava_event_builder::{Draft, EventBuilder};
    use fava_primitives::{KIND_TEXT_NOTE, RelayUrl, Signature};
    use fava_test_support::TestAccount;
    use std::collections::BTreeSet;

    async fn signed() -> Event {
        let account = TestAccount::new("verify");
        account
            .sign(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("hi")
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
    async fn held_signed_copy_replaces_an_arrival_with_an_equal_signature() {
        let good = Arc::new(signed().await);
        let mut other_body = (*good).clone();
        other_body.content = "other".into();
        let accepted = verify_event(shown(other_body, "wss://b.example"), || {
            Some(Arc::clone(&good))
        })
        .unwrap();
        assert!(Arc::ptr_eq(&accepted.event, &good));
        assert_eq!(accepted.relays.len(), 1);
    }

    #[tokio::test]
    async fn arrival_with_a_different_or_no_signature_is_skipped() {
        let good = Arc::new(signed().await);
        let mut different = (*good).clone();
        different.sig = Some(Signature::from_byte_array([7; 64]));
        let mut unsigned = (*good).clone();
        unsigned.sig = None;
        for arrival in [different, unsigned] {
            assert_eq!(
                verify_event(shown(arrival, "wss://b.example"), || Some(Arc::clone(
                    &good
                )))
                .unwrap_err(),
                VerifyError::Signature
            );
        }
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
