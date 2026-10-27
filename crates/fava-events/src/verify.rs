//! How `fava-events` decides whether to check an arriving event. Today's policy: an event
//! shown by a relay that the cache has not seen before is checked once; an event with no relay
//! source (the app's own) and an event already known by id are not.

use fava_primitives::{Event, RelayUrl, VerifyError};
use std::collections::BTreeSet;

/// Checks `event` when the policy requires it. `source` is the relays that showed the event;
/// `is_known` says whether its id is already held, and is asked only when the source needs it.
pub(crate) fn verify_event(
    event: &Event,
    source: &BTreeSet<RelayUrl>,
    is_known: impl FnOnce() -> bool,
) -> Result<(), VerifyError> {
    if source.is_empty() || is_known() {
        return Ok(());
    }
    event.verify()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_primitives::{Kind, Signature};
    use fava_test_support::TestAccount;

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
    fn relay(url: &str) -> BTreeSet<RelayUrl> {
        BTreeSet::from([RelayUrl::parse(url).unwrap()])
    }

    #[tokio::test]
    async fn unseen_relay_event_is_checked() {
        let mut event = signed().await;
        assert_eq!(
            verify_event(&event, &relay("wss://a.example"), || false),
            Ok(())
        );
        event.sig = Some(Signature::from_byte_array([7; 64]));
        assert_eq!(
            verify_event(&event, &relay("wss://a.example"), || false),
            Err(VerifyError::Signature)
        );
    }

    #[tokio::test]
    async fn known_or_local_event_is_not_checked() {
        let mut event = signed().await;
        event.sig = Some(Signature::from_byte_array([7; 64]));
        assert_eq!(
            verify_event(&event, &relay("wss://b.example"), || true),
            Ok(())
        );
        assert_eq!(
            verify_event(&event, &BTreeSet::new(), || panic!("asked")),
            Ok(())
        );
    }
}
