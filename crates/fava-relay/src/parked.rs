//! Shared parked-entry index for NIP-42 AUTH waiters in `Requests` and `PendingSends`.
//!
//! Tracks parked entries grouped by acting account (`Option<PublicKey>`), plus an eligible-head
//! index for O(1) challenge selection without scanning all subscriptions or sends. Carries no
//! copy of the declined account set and makes no AUTH policy decisions.

use std::collections::{BTreeMap, BTreeSet};

use fava_primitives::PublicKey;

/// Summary of active named accounts owned by one registry (for O(1) proactive AUTH unanimity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActiveAccountSummary {
    None,
    Single(PublicKey),
    Multiple,
}

impl ActiveAccountSummary {
    pub(crate) fn from_counts(counts: &BTreeMap<PublicKey, usize>) -> Self {
        match counts.len() {
            0 => Self::None,
            1 => Self::Single(*counts.keys().next().expect("checked len == 1")),
            _ => Self::Multiple,
        }
    }

    pub(crate) fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::None, x) | (x, Self::None) => x,
            (Self::Single(a), Self::Single(b)) if a == b => Self::Single(a),
            _ => Self::Multiple,
        }
    }
}

/// Ordered account buckets and eligible heads for entries parked on `auth-required:`.
pub(crate) struct ParkedIndex<Id: Ord + Copy> {
    /// All parked entries per account (including inactive/released entries awaiting same-session
    /// settlement on refusal).
    all_buckets: BTreeMap<Option<PublicKey>, BTreeSet<Id>>,
    /// Challenge-eligible (active) parked entries per account.
    active_buckets: BTreeMap<Option<PublicKey>, BTreeSet<Id>>,
    /// Current account bucket of each parked entry (for O(log N) removal/re-bucketing).
    entry_account: BTreeMap<Id, (Option<PublicKey>, bool)>,
    /// Minimum active ID for each currently-eligible named account bucket, keyed by ID so the
    /// lowest ID across all eligible named accounts is `.first_key_value()`.
    eligible_named_heads: BTreeMap<Id, PublicKey>,
    /// Reverse lookup from named account to its current head ID in `eligible_named_heads`.
    named_head_by_account: BTreeMap<PublicKey, Id>,
    /// Minimum active ID in the anonymous/mixed bucket when anonymous is eligible.
    eligible_anonymous_head: Option<Id>,
}

impl<Id: Ord + Copy> Default for ParkedIndex<Id> {
    fn default() -> Self {
        Self {
            all_buckets: BTreeMap::new(),
            active_buckets: BTreeMap::new(),
            entry_account: BTreeMap::new(),
            eligible_named_heads: BTreeMap::new(),
            named_head_by_account: BTreeMap::new(),
            eligible_anonymous_head: None,
        }
    }
}

impl<Id: Ord + Copy> ParkedIndex<Id> {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn clear(&mut self) {
        self.all_buckets.clear();
        self.active_buckets.clear();
        self.entry_account.clear();
        self.eligible_named_heads.clear();
        self.named_head_by_account.clear();
        self.eligible_anonymous_head = None;
    }

    /// Inserts or updates a parked entry with its current `account`, whether it is `active` for
    /// challenge selection, and whether `account` is currently `eligible` (not declined).
    pub(crate) fn upsert(
        &mut self,
        id: Id,
        account: Option<PublicKey>,
        active: bool,
        eligible: bool,
    ) {
        if let Some((old_account, old_active)) = self.entry_account.get(&id).copied() {
            if old_account == account && old_active == active {
                self.refresh_head(account, eligible);
                return;
            }
            self.remove_internal(id, old_account, old_active);
            // Old bucket's head might have changed; if old bucket had another entry and was in
            // eligible heads, refresh it with its previous eligibility!
            self.refresh_existing_head_if_present(old_account);
        }

        self.entry_account.insert(id, (account, active));
        self.all_buckets.entry(account).or_default().insert(id);
        if active {
            self.active_buckets.entry(account).or_default().insert(id);
        }
        self.refresh_head(account, eligible);
    }

    /// Removes `id` from the parked index if present.
    pub(crate) fn remove(&mut self, id: Id) {
        let Some((old_account, old_active)) = self.entry_account.remove(&id) else {
            return;
        };
        self.remove_internal(id, old_account, old_active);
        self.refresh_existing_head_if_present(old_account);
    }

    /// Removes the eligible head for `account` when AUTH declines it.
    pub(crate) fn on_decline(&mut self, account: Option<PublicKey>) {
        match account {
            Some(pk) => {
                if let Some(head_id) = self.named_head_by_account.remove(&pk) {
                    self.eligible_named_heads.remove(&head_id);
                }
            }
            None => {
                self.eligible_anonymous_head = None;
            }
        }
    }

    /// First eligible named account (by lowest active parked ID), in O(1).
    pub(crate) fn first_eligible_named(&self) -> Option<PublicKey> {
        self.eligible_named_heads.values().next().copied()
    }

    /// Whether there is an eligible anonymous/mixed parked entry, in O(1).
    pub(crate) fn has_eligible_anonymous(&self) -> bool {
        self.eligible_anonymous_head.is_some()
    }

    /// Drains parked entries matching `account_filter` (`None` = all, `Some(acct)` = just that
    /// bucket) in numeric/ID order.
    pub(crate) fn take_matching(&mut self, account_filter: Option<Option<PublicKey>>) -> Vec<Id> {
        match account_filter {
            Some(account) => {
                let ids: Vec<Id> = self
                    .all_buckets
                    .remove(&account)
                    .map(|set| set.into_iter().collect())
                    .unwrap_or_default();
                self.active_buckets.remove(&account);
                self.on_decline(account);
                for &id in &ids {
                    self.entry_account.remove(&id);
                }
                ids
            }
            None => {
                let ids: Vec<Id> = self.entry_account.keys().copied().collect();
                self.clear();
                ids
            }
        }
    }

    /// Drains all parked entry IDs (e.g. on AUTH success).
    pub(crate) fn take_all(&mut self) -> Vec<Id> {
        let ids: Vec<Id> = self.entry_account.keys().copied().collect();
        self.clear();
        ids
    }

    fn remove_internal(&mut self, id: Id, account: Option<PublicKey>, active: bool) {
        if let Some(bucket) = self.all_buckets.get_mut(&account) {
            bucket.remove(&id);
            if bucket.is_empty() {
                self.all_buckets.remove(&account);
            }
        }
        if active && let Some(bucket) = self.active_buckets.get_mut(&account) {
            bucket.remove(&id);
            if bucket.is_empty() {
                self.active_buckets.remove(&account);
            }
        }
    }

    fn refresh_head(&mut self, account: Option<PublicKey>, eligible: bool) {
        if !eligible {
            self.on_decline(account);
            return;
        }
        let new_head = self
            .active_buckets
            .get(&account)
            .and_then(|set| set.first().copied());
        match account {
            Some(pk) => {
                if let Some(old_head) = self.named_head_by_account.remove(&pk) {
                    self.eligible_named_heads.remove(&old_head);
                }
                if let Some(head) = new_head {
                    self.named_head_by_account.insert(pk, head);
                    self.eligible_named_heads.insert(head, pk);
                }
            }
            None => {
                self.eligible_anonymous_head = new_head;
            }
        }
    }

    /// When an entry leaves `account` (removal or re-bucketing), if `account` already had an
    /// eligible head, update that head to the new minimum of `active_buckets[account]`.
    /// If `account` had NO eligible head (because it was declined or empty), keep it absent.
    fn refresh_existing_head_if_present(&mut self, account: Option<PublicKey>) {
        let was_eligible = match account {
            Some(pk) => self.named_head_by_account.contains_key(&pk),
            None => self.eligible_anonymous_head.is_some(),
        };
        if was_eligible {
            self.refresh_head(account, true);
        }
    }
}
