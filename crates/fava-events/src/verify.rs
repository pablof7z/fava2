//! How `fava-events` verifies an arriving event.
//!
//! Untrusted arrivals (`VerifyTrust::Untrusted`) are always verified, even when `relays` is empty:
//! if a signed copy of the event's ID is already held (in memory or in the cache), an arrival with
//! a matching signature reuses that verified copy and keeps only its relays; a different or missing
//! signature is rejected with `VerifyError::Signature`. With no signed copy held, the arrival is
//! verified via `fava_event_model::rules::verify_event`.
//!
//! Trusted local arrivals (`VerifyTrust::TrustedLocal`) skip lookup and verification via
//! `fava_event_model::rules::verify_event`.

use fava_event_model::EventWithRelays;
use fava_event_model::rules::{self, VerifyTrust};
use fava_event_store::CacheError;
use fava_primitives::{Event, VerifyError};
use std::sync::Arc;

/// Returns the verified arrival to continue with, `Ok(Err(VerifyError))` when verification fails,
/// or `Err(CacheError)` when the held-copy cache lookup fails.
pub(crate) fn verify_event(
    arrival: EventWithRelays,
    trust: VerifyTrust,
    held: impl FnOnce() -> Result<Option<Arc<Event>>, CacheError>,
) -> Result<Result<EventWithRelays, VerifyError>, CacheError> {
    if trust == VerifyTrust::TrustedLocal {
        return Ok(rules::verify_event(&arrival.event, trust).map(|()| arrival));
    }
    if let Some(held) = held()?.filter(|held| held.sig.is_some()) {
        if arrival.event.sig != held.sig {
            return Ok(Err(VerifyError::Signature));
        }
        return Ok(Ok(EventWithRelays {
            event: held,
            relays: arrival.relays,
        }));
    }
    Ok(rules::verify_event(&arrival.event, VerifyTrust::Untrusted).map(|()| arrival))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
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
        assert!(
            verify_event(
                shown(event.clone(), "wss://a.example"),
                VerifyTrust::Untrusted,
                || Ok(None),
            )
            .unwrap()
            .is_ok()
        );
        event.sig = Some(Signature::from_byte_array([7; 64]));
        assert_eq!(
            verify_event(
                shown(event, "wss://a.example"),
                VerifyTrust::Untrusted,
                || Ok(None),
            )
            .unwrap()
            .unwrap_err(),
            VerifyError::Signature
        );
    }

    #[tokio::test]
    async fn untrusted_empty_relays_event_is_always_checked() {
        let valid = signed().await;
        assert!(
            verify_event(
                EventWithRelays {
                    event: Arc::new(valid.clone()),
                    relays: BTreeSet::new(),
                },
                VerifyTrust::Untrusted,
                || Ok(None),
            )
            .unwrap()
            .is_ok()
        );

        let mut unsigned = valid.clone();
        unsigned.sig = None;
        assert_eq!(
            verify_event(
                EventWithRelays {
                    event: Arc::new(unsigned),
                    relays: BTreeSet::new(),
                },
                VerifyTrust::Untrusted,
                || Ok(None),
            )
            .unwrap()
            .unwrap_err(),
            VerifyError::Unsigned
        );

        let mut forged = valid;
        forged.sig = Some(Signature::from_byte_array([7; 64]));
        assert_eq!(
            verify_event(
                EventWithRelays {
                    event: Arc::new(forged),
                    relays: BTreeSet::new(),
                },
                VerifyTrust::Untrusted,
                || Ok(None),
            )
            .unwrap()
            .unwrap_err(),
            VerifyError::Signature
        );
    }

    #[tokio::test]
    async fn held_signed_copy_replaces_an_arrival_with_an_equal_signature() {
        let good = Arc::new(signed().await);
        let mut other_body = (*good).clone();
        other_body.content = "other".into();
        let accepted = verify_event(
            shown(other_body, "wss://b.example"),
            VerifyTrust::Untrusted,
            || Ok(Some(Arc::clone(&good))),
        )
        .unwrap()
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
                verify_event(
                    shown(arrival, "wss://b.example"),
                    VerifyTrust::Untrusted,
                    || Ok(Some(Arc::clone(&good))),
                )
                .unwrap()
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
            verify_event(
                shown(forged, "wss://b.example"),
                VerifyTrust::Untrusted,
                || Ok(Some(Arc::new(unsigned))),
            )
            .unwrap()
            .unwrap_err(),
            VerifyError::Signature
        );
    }

    #[tokio::test]
    async fn trusted_local_event_is_neither_checked_nor_looked_up() {
        let mut event = signed().await;
        event.sig = Some(Signature::from_byte_array([7; 64]));
        let local = EventWithRelays {
            event: Arc::new(event),
            relays: BTreeSet::new(),
        };
        assert!(
            verify_event(local, VerifyTrust::TrustedLocal, || panic!("asked"))
                .unwrap()
                .is_ok()
        );
    }

    #[tokio::test]
    async fn cache_error_in_held_lookup_is_propagated() {
        let event = signed().await;
        let err = verify_event(
            shown(event, "wss://a.example"),
            VerifyTrust::Untrusted,
            || Err(CacheError("boom".into())),
        )
        .unwrap_err();
        assert_eq!(err, CacheError("boom".into()));
    }
}
