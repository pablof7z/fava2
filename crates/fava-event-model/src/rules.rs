//! Single-owner Nostr event verification and lifecycle admission rules.

use std::collections::BTreeSet;

use fava_primitives::{
    Event, KIND_EVENT_DELETION, Timestamp, VerifyError, coordinates, event_ids, is_addressable,
    is_replaceable,
};

use crate::{CoordinateState, DeletionTarget, EventRank, expired};

/// Whether an event's cryptographic identity must be verified before admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyTrust {
    /// Always run full event ID and BIP-340 signature verification.
    Untrusted,
    /// Caller explicitly vouches for a local/unsigned app draft.
    TrustedLocal,
}

/// Structured result of evaluating an incoming event through verification, policy,
/// lifecycle rules, and storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionOutcome {
    /// Accepted and written to storage.
    Stored,
    /// Already present with the same event id.
    Duplicate,
    /// Ephemeral event accepted for live delivery only (not persisted).
    Ephemeral,
    /// Replaceable or addressable event superseded by a newer version.
    Superseded,
    /// Event failed ID hash or signature verification.
    Invalid(VerifyError),
    /// Event is covered by an existing NIP-09 deletion marker.
    Deleted,
    /// Event is past its NIP-40 expiration timestamp.
    Expired,
    /// Rejected by a caller-supplied relay policy with a machine-readable reason.
    Rejected(String),
    /// Rejected because the underlying storage layer reported an error.
    StorageError(String),
}

impl AdmissionOutcome {
    /// Formats the NIP-01 `OK` `(accepted, message)` reply pair.
    pub fn ok_reply(&self) -> (bool, String) {
        match self {
            Self::Stored | Self::Ephemeral => (true, String::new()),
            Self::Duplicate => (true, "duplicate: already have this event".to_owned()),
            Self::Superseded => (
                false,
                "invalid: event superseded by newer version".to_owned(),
            ),
            Self::Invalid(error) => (false, format!("invalid: {error}")),
            Self::Deleted => (false, "blocked: event was deleted".to_owned()),
            Self::Expired => (false, "invalid: event expired".to_owned()),
            Self::Rejected(reason) => (false, reason.clone()),
            Self::StorageError(reason) => (false, format!("error: {reason}")),
        }
    }

    /// Whether the relay acknowledges this outcome with `OK true`.
    pub fn is_accepted(&self) -> bool {
        matches!(self, Self::Stored | Self::Duplicate | Self::Ephemeral)
    }
}

/// Verifies `event` according to `trust`.
pub fn verify_event(event: &Event, trust: VerifyTrust) -> Result<(), VerifyError> {
    match trust {
        VerifyTrust::Untrusted => event.verify(),
        VerifyTrust::TrustedLocal => Ok(()),
    }
}

/// Extracts deduplicated NIP-09 deletion targets from a kind `5` event.
///
/// - `e` tags produce [`DeletionTarget::Id`] scoped to `event.pubkey`.
/// - `a` tags matching `event.pubkey` normalize replaceable kinds to an empty identifier,
///   preserve addressable identifiers verbatim, and ignore regular/ephemeral kinds.
pub fn deletion_targets(event: &Event) -> Vec<DeletionTarget> {
    if event.kind != KIND_EVENT_DELETION {
        return Vec::new();
    }
    let mut targets = BTreeSet::new();
    for id in event_ids(event) {
        targets.insert(DeletionTarget::Id {
            id,
            author: event.pubkey,
        });
    }
    for mut coordinate in coordinates(event) {
        if coordinate.public_key != event.pubkey {
            continue;
        }
        if is_replaceable(coordinate.kind) {
            coordinate.identifier.clear();
        } else if !is_addressable(coordinate.kind) {
            continue;
        }
        targets.insert(DeletionTarget::Coordinate {
            coordinate,
            before: event.created_at,
        });
    }
    targets.into_iter().collect()
}

/// Returns whether `incoming` supersedes `existing` under NIP-01 rank order
/// (newer `created_at`, breaking ties by lowest event id).
pub fn supersedes(incoming: &Event, existing: EventRank) -> bool {
    EventRank::of(incoming).newer_than(existing)
}

/// Evaluates expiry, deletion markers, existing duplicate ID (regular or same-ID replaceable),
/// and replaceable/addressable superseding in one authoritative pass.
pub fn check_lifecycle_gate(
    event: &Event,
    now: Timestamp,
    exists: bool,
    id_deleted: bool,
    coordinate_state: Option<&CoordinateState>,
) -> Result<(), AdmissionOutcome> {
    if expired(event, now) {
        return Err(AdmissionOutcome::Expired);
    }
    if id_deleted {
        return Err(AdmissionOutcome::Deleted);
    }
    let coordinate_state = event.coordinate().and(coordinate_state);
    if let Some(state) = coordinate_state
        && state
            .deleted_before
            .is_some_and(|cutoff| event.created_at <= cutoff)
    {
        return Err(AdmissionOutcome::Deleted);
    }
    if exists {
        return Err(AdmissionOutcome::Duplicate);
    }
    if let Some(latest) = coordinate_state.and_then(|state| state.latest) {
        if latest.id == event.id {
            return Err(AdmissionOutcome::Duplicate);
        }
        if !supersedes(event, latest) {
            return Err(AdmissionOutcome::Superseded);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_primitives::{Coordinate, EventId, KIND_METADATA, KIND_TEXT_NOTE, Signature, Tag};
    use fava_test_support::TestAccount;

    async fn signed_event(
        account: &TestAccount,
        kind: u16,
        created_at: u64,
        tags: Vec<Tag>,
        content: &str,
    ) -> Event {
        account
            .sign(
                EventBuilder::new()
                    .kind(kind)
                    .set_content(content)
                    .add_tags(tags)
                    .created_at(Timestamp::from_secs(created_at))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await
    }

    #[tokio::test]
    async fn verify_event_enforces_untrusted_and_allows_trusted_local() {
        let alice = TestAccount::new("alice");
        let signed = signed_event(&alice, KIND_TEXT_NOTE, 10, vec![], "hi").await;
        assert_eq!(verify_event(&signed, VerifyTrust::Untrusted), Ok(()));
        assert_eq!(verify_event(&signed, VerifyTrust::TrustedLocal), Ok(()));

        let mut unsigned = signed.clone();
        unsigned.sig = None;
        assert_eq!(
            verify_event(&unsigned, VerifyTrust::Untrusted),
            Err(VerifyError::Unsigned)
        );
        assert_eq!(verify_event(&unsigned, VerifyTrust::TrustedLocal), Ok(()));

        let mut bad_sig = signed.clone();
        bad_sig.sig = Some(Signature::from_byte_array([7; 64]));
        assert_eq!(
            verify_event(&bad_sig, VerifyTrust::Untrusted),
            Err(VerifyError::Signature)
        );

        let mut bad_id = signed;
        bad_id.content = "tampered".into();
        assert_eq!(
            verify_event(&bad_id, VerifyTrust::Untrusted),
            Err(VerifyError::Id)
        );
    }

    #[test]
    fn admission_outcome_formats_ok_reply_and_acceptance() {
        let cases = [
            (AdmissionOutcome::Stored, true, ""),
            (
                AdmissionOutcome::Duplicate,
                true,
                "duplicate: already have this event",
            ),
            (AdmissionOutcome::Ephemeral, true, ""),
            (
                AdmissionOutcome::Superseded,
                false,
                "invalid: event superseded by newer version",
            ),
            (
                AdmissionOutcome::Invalid(VerifyError::Signature),
                false,
                "invalid: event signature is invalid",
            ),
            (
                AdmissionOutcome::Deleted,
                false,
                "blocked: event was deleted",
            ),
            (AdmissionOutcome::Expired, false, "invalid: event expired"),
            (
                AdmissionOutcome::Rejected("restricted: members only".into()),
                false,
                "restricted: members only",
            ),
            (
                AdmissionOutcome::StorageError("disk full".into()),
                false,
                "error: disk full",
            ),
        ];

        for (outcome, expected_ok, expected_msg) in cases {
            assert_eq!(outcome.is_accepted(), expected_ok);
            assert_eq!(outcome.ok_reply(), (expected_ok, expected_msg.to_owned()));
        }
    }

    #[tokio::test]
    async fn deletion_targets_normalizes_replaceable_filters_non_coord_kinds_and_dedups() {
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let pk_alice = alice.public_key();
        let pk_bob = bob.public_key();
        let target_id = EventId::from_byte_array([0xaa; 32]);

        let deletion = signed_event(
            &alice,
            KIND_EVENT_DELETION,
            500,
            vec![
                Tag::event(target_id),
                Tag::event(target_id),
                // Replaceable with stray d-identifier and empty identifier -> dedup to one normalized target
                Tag::custom("a", [format!("0:{pk_alice}:stray")]),
                Tag::custom("a", [format!("0:{pk_alice}:")]),
                Tag::custom("a", [format!("10002:{pk_alice}:extra")]),
                // Addressable keeps its exact identifier (both non-empty and empty)
                Tag::custom("a", [format!("30023:{pk_alice}:slug")]),
                Tag::custom("a", [format!("30023:{pk_alice}:slug")]),
                Tag::custom("a", [format!("30023:{pk_alice}:")]),
                // Regular and ephemeral kinds are ignored
                Tag::custom("a", [format!("1:{pk_alice}:bad")]),
                Tag::custom("a", [format!("20000:{pk_alice}:bad")]),
                // Different author is ignored
                Tag::custom("a", [format!("0:{pk_bob}:")]),
                Tag::custom("a", [format!("30023:{pk_bob}:slug")]),
            ],
            "delete",
        )
        .await;

        let expected: BTreeSet<DeletionTarget> = [
            DeletionTarget::Id {
                id: target_id,
                author: pk_alice,
            },
            DeletionTarget::Coordinate {
                coordinate: Coordinate::new(0, pk_alice),
                before: Timestamp::from_secs(500),
            },
            DeletionTarget::Coordinate {
                coordinate: Coordinate::new(10_002, pk_alice),
                before: Timestamp::from_secs(500),
            },
            DeletionTarget::Coordinate {
                coordinate: Coordinate::new(30_023, pk_alice).identifier("slug"),
                before: Timestamp::from_secs(500),
            },
            DeletionTarget::Coordinate {
                coordinate: Coordinate::new(30_023, pk_alice),
                before: Timestamp::from_secs(500),
            },
        ]
        .into_iter()
        .collect();

        let targets = deletion_targets(&deletion);
        assert_eq!(targets.len(), expected.len());
        assert_eq!(targets.into_iter().collect::<BTreeSet<_>>(), expected);

        // Non-kind-5 events produce no deletion targets even if they have e/a tags.
        let note = signed_event(
            &alice,
            KIND_TEXT_NOTE,
            500,
            vec![
                Tag::event(target_id),
                Tag::custom("a", [format!("0:{pk_alice}:")]),
            ],
            "not a deletion",
        )
        .await;
        assert!(deletion_targets(&note).is_empty());
    }

    #[tokio::test]
    async fn supersedes_uses_timestamp_then_lowest_id_tie_break() {
        let alice = TestAccount::new("alice");
        let older = signed_event(&alice, KIND_METADATA, 10, vec![], "old").await;
        let newer = signed_event(&alice, KIND_METADATA, 20, vec![], "new").await;

        assert!(supersedes(&newer, EventRank::of(&older)));
        assert!(!supersedes(&older, EventRank::of(&newer)));
        assert!(!supersedes(&older, EventRank::of(&older)));

        let tie_a = signed_event(&alice, KIND_METADATA, 10, vec![], "a").await;
        let tie_b = signed_event(&alice, KIND_METADATA, 10, vec![], "b").await;
        let (low, high) = if tie_a.id < tie_b.id {
            (tie_a, tie_b)
        } else {
            (tie_b, tie_a)
        };
        assert!(supersedes(&low, EventRank::of(&high)));
        assert!(!supersedes(&high, EventRank::of(&low)));
    }

    #[tokio::test]
    async fn check_lifecycle_gate_evaluates_expiry_deletion_duplicate_and_superseding() {
        let alice = TestAccount::new("alice");
        let now = Timestamp::from_secs(1_000);

        // Expired event rejected before anything else.
        let exp = signed_event(
            &alice,
            KIND_TEXT_NOTE,
            900,
            vec![Tag::expiration(Timestamp::from_secs(999))],
            "expired",
        )
        .await;
        assert_eq!(
            check_lifecycle_gate(&exp, now, true, true, None),
            Err(AdmissionOutcome::Expired)
        );
        // Expiration == now is not yet expired (NIP-40: expired when expiration < now).
        let boundary = signed_event(
            &alice,
            KIND_TEXT_NOTE,
            900,
            vec![Tag::expiration(now)],
            "boundary",
        )
        .await;
        assert_eq!(
            check_lifecycle_gate(&boundary, now, false, false, None),
            Ok(())
        );

        // Regular event: id_deleted -> Deleted, exists -> Duplicate, fresh -> Ok.
        let note = signed_event(&alice, KIND_TEXT_NOTE, 900, vec![], "hi").await;
        assert_eq!(
            check_lifecycle_gate(&note, now, true, true, None),
            Err(AdmissionOutcome::Deleted)
        );
        assert_eq!(
            check_lifecycle_gate(&note, now, true, false, None),
            Err(AdmissionOutcome::Duplicate)
        );
        assert_eq!(check_lifecycle_gate(&note, now, false, false, None), Ok(()));

        // Replaceable event: coordinate cutoff, same-ID Duplicate, older Superseded, newer Ok.
        let v1 = signed_event(&alice, KIND_METADATA, 100, vec![], "v1").await;
        let v2 = signed_event(&alice, KIND_METADATA, 200, vec![], "v2").await;

        let deleted_state = CoordinateState {
            latest: None,
            deleted_before: Some(Timestamp::from_secs(100)),
        };
        assert_eq!(
            check_lifecycle_gate(&v1, now, false, false, Some(&deleted_state)),
            Err(AdmissionOutcome::Deleted)
        );
        assert_eq!(
            check_lifecycle_gate(&v2, now, false, false, Some(&deleted_state)),
            Ok(())
        );

        let current_v2 = CoordinateState {
            latest: Some(EventRank::of(&v2)),
            deleted_before: None,
        };
        // Same-ID re-submission of current replaceable returns Duplicate even when exists == false.
        assert_eq!(
            check_lifecycle_gate(&v2, now, false, false, Some(&current_v2)),
            Err(AdmissionOutcome::Duplicate)
        );
        // Older replaceable returns Superseded.
        assert_eq!(
            check_lifecycle_gate(&v1, now, false, false, Some(&current_v2)),
            Err(AdmissionOutcome::Superseded)
        );
        // Newer replaceable passes.
        let current_v1 = CoordinateState {
            latest: Some(EventRank::of(&v1)),
            deleted_before: None,
        };
        assert_eq!(
            check_lifecycle_gate(&v2, now, false, false, Some(&current_v1)),
            Ok(())
        );
    }
}
