//! Indexed filter candidate selection for coverage, subtraction, and pending absorption.
//!
//! Consumes the coverage requirements and absorption keys defined in `cover.rs` without duplicating
//! filter semantics.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use fava_primitives::FilterSnapshot;

use crate::cover::{
    AbsorbKey, CoverageMatch, CoverageQuery, Field, FieldValue, TimeWindow, absorb_keys,
    first_present_field, for_each_field_values, time_window,
};

/// Reference to one filter inside a relay subscription: `(numeric_sub_id, filter_position)`.
pub(crate) type FilterRef = (u64, usize);

/// Result of looking up an absorption target for an uncovered residual filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AbsorbMatch {
    Exact(FilterRef),
    Elide(FilterRef, Field),
}

/// Optional work-counter sink used only in tests to prove O(affected) work.
#[cfg(test)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SearchStats {
    pub(crate) anchor_value_lookups: usize,
    pub(crate) reached_partitions: usize,
    pub(crate) posting_seeks: usize,
    pub(crate) membership_probes: usize,
    pub(crate) visited_entries: usize,
}

#[cfg(not(test))]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SearchStats;

impl SearchStats {
    pub(crate) fn new() -> Self {
        #[cfg(test)]
        {
            Self::default()
        }
        #[cfg(not(test))]
        {
            Self
        }
    }

    #[inline]
    fn bump_anchor_lookup(&mut self) {
        #[cfg(test)]
        {
            self.anchor_value_lookups += 1;
        }
    }

    #[inline]
    fn bump_reached_partition(&mut self) {
        #[cfg(test)]
        {
            self.reached_partitions += 1;
        }
    }

    #[inline]
    fn bump_posting_seek(&mut self) {
        #[cfg(test)]
        {
            self.posting_seeks += 1;
        }
    }

    #[inline]
    fn bump_membership_probe(&mut self) {
        #[cfg(test)]
        {
            self.membership_probes += 1;
        }
    }

    #[inline]
    fn bump_visited_entry(&mut self) {
        #[cfg(test)]
        {
            self.visited_entries += 1;
        }
    }
}

/// One `(time_window, anchor_field)` partition of unlimited open filters.
#[derive(Default)]
struct AnchorPartition {
    /// Every filter reference in this partition (ordered by `FilterRef`).
    members: BTreeSet<FilterRef>,
    /// For each field present on any filter in this partition, the refs that have it present.
    presence: BTreeMap<Field, BTreeSet<FilterRef>>,
    /// For each field and typed value, the refs in this partition containing that value.
    postings: BTreeMap<Field, BTreeMap<FieldValue, BTreeSet<FilterRef>>>,
}

impl AnchorPartition {
    fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    fn insert(&mut self, reference: FilterRef, filter: &FilterSnapshot) {
        self.members.insert(reference);
        for_each_field_values(filter, |field, values| {
            self.presence.entry(field).or_default().insert(reference);
            if !values.is_empty() {
                let by_val = self.postings.entry(field).or_default();
                for val in values {
                    by_val.entry(val).or_default().insert(reference);
                }
            }
        });
    }

    fn remove(&mut self, reference: FilterRef, filter: &FilterSnapshot) {
        self.members.remove(&reference);
        for_each_field_values(filter, |field, values| {
            if let Some(pres) = self.presence.get_mut(&field) {
                pres.remove(&reference);
                if pres.is_empty() {
                    self.presence.remove(&field);
                }
            }
            if !values.is_empty()
                && let Some(by_val) = self.postings.get_mut(&field)
            {
                for val in values {
                    if let Some(posting) = by_val.get_mut(&val) {
                        posting.remove(&reference);
                        if posting.is_empty() {
                            by_val.remove(&val);
                        }
                    }
                }
                if by_val.is_empty() {
                    self.postings.remove(&field);
                }
            }
        });
    }
}

/// Ordered candidate index for coverage (full + partial) and pending absorption.
#[derive(Default)]
pub(crate) struct FilterCandidates {
    /// Exact-match index for limited (`limit.is_some()`) coverable filters.
    limited: BTreeMap<FilterSnapshot, BTreeSet<FilterRef>>,
    /// Fieldless unlimited coverable filters keyed by `(since, until)`.
    fieldless: BTreeMap<TimeWindow, BTreeSet<FilterRef>>,
    /// Unlimited coverable filters partitioned by `(time_window, first_present_field)`.
    partitions: BTreeMap<(TimeWindow, Field), AnchorPartition>,
    /// Absorption index: exact pending filter match.
    absorb_exact: BTreeMap<FilterSnapshot, BTreeSet<FilterRef>>,
    /// Absorption index: one-present-field-elided pending filter match.
    absorb_elided: BTreeMap<(Field, FilterSnapshot), BTreeSet<FilterRef>>,
}

/// Prepared handles to the anchor partitions reached by an unlimited query.
pub(crate) struct ReachedAnchors {
    pub(crate) time: TimeWindow,
    pub(crate) anchors: Vec<Field>,
}

impl FilterCandidates {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn clear(&mut self) {
        self.limited.clear();
        self.fieldless.clear();
        self.partitions.clear();
        self.absorb_exact.clear();
        self.absorb_elided.clear();
    }

    /// Inserts `reference` into the coverage index.
    pub(crate) fn insert_coverage(&mut self, reference: FilterRef, filter: &FilterSnapshot) {
        if filter.limit.is_some() {
            self.limited
                .entry(filter.clone())
                .or_default()
                .insert(reference);
            return;
        }
        let time = time_window(filter);
        match first_present_field(filter) {
            None => {
                self.fieldless.entry(time).or_default().insert(reference);
            }
            Some(anchor) => {
                self.partitions
                    .entry((time, anchor))
                    .or_default()
                    .insert(reference, filter);
            }
        }
    }

    /// Removes `reference` from the coverage index.
    pub(crate) fn remove_coverage(&mut self, reference: FilterRef, filter: &FilterSnapshot) {
        if filter.limit.is_some() {
            if let Some(set) = self.limited.get_mut(filter) {
                set.remove(&reference);
                if set.is_empty() {
                    self.limited.remove(filter);
                }
            }
            return;
        }
        let time = time_window(filter);
        match first_present_field(filter) {
            None => {
                if let Some(set) = self.fieldless.get_mut(&time) {
                    set.remove(&reference);
                    if set.is_empty() {
                        self.fieldless.remove(&time);
                    }
                }
            }
            Some(anchor) => {
                let key = (time, anchor);
                let empty = if let Some(partition) = self.partitions.get_mut(&key) {
                    partition.remove(reference, filter);
                    partition.is_empty()
                } else {
                    false
                };
                if empty {
                    self.partitions.remove(&key);
                }
            }
        }
    }

    /// Inserts `reference` into the pending-absorption index.
    pub(crate) fn insert_absorb(&mut self, reference: FilterRef, filter: &FilterSnapshot) {
        for key in absorb_keys(filter) {
            match key {
                AbsorbKey::Exact(exact) => {
                    self.absorb_exact
                        .entry(exact)
                        .or_default()
                        .insert(reference);
                }
                AbsorbKey::Elide(field, without) => {
                    self.absorb_elided
                        .entry((field, without))
                        .or_default()
                        .insert(reference);
                }
            }
        }
    }

    /// Removes `reference` from the pending-absorption index.
    pub(crate) fn remove_absorb(&mut self, reference: FilterRef, filter: &FilterSnapshot) {
        for key in absorb_keys(filter) {
            match key {
                AbsorbKey::Exact(exact) => {
                    if let Some(set) = self.absorb_exact.get_mut(&exact) {
                        set.remove(&reference);
                        if set.is_empty() {
                            self.absorb_exact.remove(&exact);
                        }
                    }
                }
                AbsorbKey::Elide(field, without) => {
                    let k = (field, without);
                    if let Some(set) = self.absorb_elided.get_mut(&k) {
                        set.remove(&reference);
                        if set.is_empty() {
                            self.absorb_elided.remove(&k);
                        }
                    }
                }
            }
        }
    }

    /// Finds the first pending filter reference that can absorb `rest` in `(sub_id, pos)` order.
    /// Within the same reference, prefers `Exact` over `Elide`, then `Field` order.
    pub(crate) fn find_absorb(&self, rest: &FilterSnapshot) -> Option<AbsorbMatch> {
        let mut best: Option<(FilterRef, Option<Field>)> = None;
        for key in absorb_keys(rest) {
            let (candidate_ref, field) = match &key {
                AbsorbKey::Exact(exact) => (
                    self.absorb_exact
                        .get(exact)
                        .and_then(|s| s.first().copied()),
                    None,
                ),
                AbsorbKey::Elide(field, without) => (
                    self.absorb_elided
                        .get(&(*field, without.clone()))
                        .and_then(|s| s.first().copied()),
                    Some(*field),
                ),
            };
            if let Some(r) = candidate_ref {
                let better = match best {
                    None => true,
                    Some((best_ref, best_field)) => {
                        r < best_ref || (r == best_ref && field < best_field)
                    }
                };
                if better {
                    best = Some((r, field));
                }
            }
        }
        best.map(|(r, field)| match field {
            None => AbsorbMatch::Exact(r),
            Some(f) => AbsorbMatch::Elide(r, f),
        })
    }

    /// Exact lookup for a limited query filter.
    pub(crate) fn find_limited(&self, filter: &FilterSnapshot) -> Option<FilterRef> {
        self.limited.get(filter).and_then(|s| s.first().copied())
    }

    /// Finds the anchor partitions reachable by an unlimited query.
    pub(crate) fn reach_anchors(
        &self,
        time: TimeWindow,
        query_fields: &BTreeMap<Field, Vec<FieldValue>>,
        stats: &mut SearchStats,
    ) -> ReachedAnchors {
        let mut anchors = Vec::new();
        for (&field, values) in query_fields {
            if values.is_empty() {
                // Explicitly empty query field: seek partition membership directly.
                stats.bump_anchor_lookup();
                if self
                    .partitions
                    .get(&(time, field))
                    .is_some_and(|p| !p.is_empty())
                {
                    stats.bump_reached_partition();
                    anchors.push(field);
                }
            } else {
                // Nonempty query field: seek (time, anchor, anchor, value) for each query value.
                let anchor_postings = self
                    .partitions
                    .get(&(time, field))
                    .and_then(|p| p.postings.get(&field));
                let mut hit = false;
                for val in values {
                    stats.bump_anchor_lookup();
                    if let Some(by_val) = anchor_postings
                        && by_val.contains_key(val)
                    {
                        hit = true;
                    }
                }
                if hit {
                    stats.bump_reached_partition();
                    anchors.push(field);
                }
            }
        }
        ReachedAnchors { time, anchors }
    }

    /// Finds the first full coverage match for `query` (limited or unlimited).
    pub(crate) fn find_full(
        &self,
        query: &CoverageQuery,
        reached: Option<&ReachedAnchors>,
        stats: &mut SearchStats,
    ) -> Option<FilterRef> {
        match query {
            CoverageQuery::ExactLimited(filter) => self.find_limited(filter),
            CoverageQuery::Unlimited { time, fields } => {
                let mut best: Option<FilterRef> =
                    self.fieldless.get(time).and_then(|s| s.first().copied());
                let Some(reached) = reached else {
                    return best;
                };
                for &anchor in &reached.anchors {
                    let Some(partition) = self.partitions.get(&(reached.time, anchor)) else {
                        continue;
                    };
                    if let Some(candidate) = eval_partition_full(partition, fields, None, stats) {
                        best = Some(best.map_or(candidate, |b| b.min(candidate)));
                    }
                }
                best
            }
        }
    }

    /// Finds the first full or single-field partial match strictly after `cursor` for an unlimited
    /// query, using the previously reached anchor partition upper bound.
    pub(crate) fn find_next_subtraction(
        &self,
        query_fields: &BTreeMap<Field, Vec<FieldValue>>,
        reached: &ReachedAnchors,
        cursor: Option<FilterRef>,
        stats: &mut SearchStats,
    ) -> Option<(FilterRef, CoverageMatch)> {
        let mut best: Option<(FilterRef, CoverageMatch)> = None;
        for &anchor in &reached.anchors {
            let Some(partition) = self.partitions.get(&(reached.time, anchor)) else {
                continue;
            };
            if let Some((candidate, kind)) =
                eval_partition_subtraction(partition, query_fields, cursor, stats)
            {
                let better = best.is_none_or(|(b_ref, _)| candidate < b_ref);
                if better {
                    best = Some((candidate, kind));
                }
            }
        }
        best
    }
}

/// Whole-field constraint inside one `AnchorPartition`.
enum WholeSpec<'a> {
    /// Impossible to satisfy (e.g. missing value posting on a field present on all members).
    Empty,
    /// Satisfied only when `r ∉ pres` (at least one query value posting is missing, but some
    /// partition members omit this field).
    AbsentOnly {
        pres: &'a BTreeSet<FilterRef>,
    },
    /// Field is present on every partition member (`absent_count == 0`) and all query values have
    /// postings (sorted shortest first).
    PresentAll {
        postings: Vec<&'a BTreeSet<FilterRef>>,
    },
    /// Satisfied when `r ∉ pres || ∀p ∈ postings: r ∈ p`.
    AbsentOrPresentAll {
        pres: &'a BTreeSet<FilterRef>,
        postings: Vec<&'a BTreeSet<FilterRef>>,
    },
}

impl<'a> WholeSpec<'a> {
    fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    fn matches(&self, r: FilterRef, stats: &mut SearchStats) -> bool {
        match self {
            Self::Empty => false,
            Self::AbsentOnly { pres } => {
                stats.bump_membership_probe();
                !pres.contains(&r)
            }
            Self::PresentAll { postings } => {
                for p in postings {
                    stats.bump_membership_probe();
                    if !p.contains(&r) {
                        return false;
                    }
                }
                true
            }
            Self::AbsentOrPresentAll { pres, postings } => {
                stats.bump_membership_probe();
                if !pres.contains(&r) {
                    return true;
                }
                for p in postings {
                    stats.bump_membership_probe();
                    if !p.contains(&r) {
                        return false;
                    }
                }
                true
            }
        }
    }
}

/// Strictly-partial constraint for one nonempty query field inside an `AnchorPartition`.
struct PartialSpec<'a> {
    /// Existing value postings for query values of this field (non-empty).
    present_postings: Vec<&'a BTreeSet<FilterRef>>,
    /// True iff EVERY query value had a posting (so a ref in ALL postings is `Whole`, not `Partial`).
    all_vals_present: bool,
}

impl<'a> PartialSpec<'a> {
    fn is_strictly_partial(&self, r: FilterRef, stats: &mut SearchStats) -> bool {
        if !self.all_vals_present {
            // At least one query value has no posting, so any ref in the union is strictly partial.
            return true;
        }
        // Must miss at least one posting (otherwise it's Whole).
        for p in &self.present_postings {
            stats.bump_membership_probe();
            if !p.contains(&r) {
                return true;
            }
        }
        false
    }

    fn estimated_len(&self) -> usize {
        self.present_postings.iter().map(|p| p.len()).sum()
    }
}

struct FieldEval<'a> {
    field: Field,
    whole: WholeSpec<'a>,
    partial: Option<PartialSpec<'a>>,
}

struct PartitionEval<'a> {
    partition: &'a AnchorPartition,
    omitted_present: Vec<&'a BTreeSet<FilterRef>>,
    fields: Vec<FieldEval<'a>>,
}

fn prepare_partition<'a>(
    partition: &'a AnchorPartition,
    query_fields: &BTreeMap<Field, Vec<FieldValue>>,
) -> Option<PartitionEval<'a>> {
    let total = partition.members.len();
    let mut omitted_present = Vec::new();
    for (field, pres) in &partition.presence {
        if !query_fields.contains_key(field) {
            if pres.len() == total {
                // Omitted query field is present on every filter in this partition: zero matches.
                return None;
            }
            omitted_present.push(pres);
        }
    }

    let mut fields = Vec::new();
    for (&field, q_vals) in query_fields {
        let Some(pres) = partition.presence.get(&field) else {
            // Field absent from the entire partition: imposes no checks and has no partial branch.
            continue;
        };
        if q_vals.is_empty() {
            // Explicitly empty query field: Whole = all, Partial = empty.
            continue;
        }
        let absent_count = total - pres.len();
        let by_val = partition.postings.get(&field);
        let mut present_postings: Vec<&'a BTreeSet<FilterRef>> = Vec::with_capacity(q_vals.len());
        let mut all_vals_present = true;
        for val in q_vals {
            if let Some(posting) = by_val.and_then(|m| m.get(val)) {
                present_postings.push(posting);
            } else {
                all_vals_present = false;
            }
        }
        present_postings.sort_by_key(|p| p.len());

        let whole = if !all_vals_present {
            if absent_count == 0 {
                WholeSpec::Empty
            } else {
                WholeSpec::AbsentOnly { pres }
            }
        } else if absent_count == 0 {
            WholeSpec::PresentAll {
                postings: present_postings.clone(),
            }
        } else {
            WholeSpec::AbsentOrPresentAll {
                pres,
                postings: present_postings.clone(),
            }
        };

        let partial = if present_postings.is_empty() {
            None
        } else {
            Some(PartialSpec {
                present_postings,
                all_vals_present,
            })
        };

        fields.push(FieldEval {
            field,
            whole,
            partial,
        });
    }

    Some(PartitionEval {
        partition,
        omitted_present,
        fields,
    })
}

fn range_after<'a>(
    set: &'a BTreeSet<FilterRef>,
    cursor: Option<FilterRef>,
    stats: &mut SearchStats,
) -> std::collections::btree_set::Range<'a, FilterRef> {
    stats.bump_posting_seek();
    match cursor {
        None => set.range(..),
        Some(c) => set.range((Bound::Excluded(c), Bound::Unbounded)),
    }
}

fn eval_branch(
    eval: &PartitionEval<'_>,
    partial_idx: Option<usize>,
    cursor: Option<FilterRef>,
    stats: &mut SearchStats,
) -> Option<FilterRef> {
    // Fail fast: if any required Whole field is empty, skip immediately without expanding unions.
    for (idx, f) in eval.fields.iter().enumerate() {
        if Some(idx) == partial_idx {
            f.partial.as_ref()?;
        } else if f.whole.is_empty() {
            return None;
        }
    }

    // Choose the shortest driver:
    // - `PresentAll` shortest posting
    // - `PartialSpec` union (if `partial_idx` is set)
    // - Fallback: `partition.members`
    enum Driver<'a> {
        SinglePosting(&'a BTreeSet<FilterRef>, usize), // (set, skip_field_idx)
        PartialUnion(usize),                           // field_idx
        AllMembers,
    }

    let mut best_driver = Driver::AllMembers;
    let mut best_len = eval.partition.members.len();

    for (idx, f) in eval.fields.iter().enumerate() {
        if Some(idx) == partial_idx {
            let p = f.partial.as_ref().expect("checked above");
            let est = p.estimated_len();
            if est < best_len {
                best_len = est;
                best_driver = Driver::PartialUnion(idx);
            }
        } else if let WholeSpec::PresentAll { postings } = &f.whole {
            let len = postings[0].len();
            if len <= best_len {
                best_len = len;
                best_driver = Driver::SinglePosting(postings[0], idx);
            }
        }
    }

    let check_candidate = |r: FilterRef,
                           skip_whole_idx: Option<usize>,
                           partial_already_in_union: bool,
                           stats: &mut SearchStats|
     -> bool {
        // 1. Check omitted fields must be absent.
        for pres in &eval.omitted_present {
            stats.bump_membership_probe();
            if pres.contains(&r) {
                return false;
            }
        }
        // 2. Check all Whole fields.
        for (idx, f) in eval.fields.iter().enumerate() {
            if Some(idx) == partial_idx {
                continue;
            }
            if Some(idx) == skip_whole_idx {
                // Already known to be in postings[0]; check remaining postings[1..].
                if let WholeSpec::PresentAll { postings } = &f.whole {
                    for p in &postings[1..] {
                        stats.bump_membership_probe();
                        if !p.contains(&r) {
                            return false;
                        }
                    }
                }
                continue;
            }
            if !f.whole.matches(r, stats) {
                return false;
            }
        }
        // 3. Check Partial field if present.
        if let Some(p_idx) = partial_idx {
            let p = eval.fields[p_idx].partial.as_ref().expect("checked");
            if !partial_already_in_union {
                let mut in_any = false;
                for posting in &p.present_postings {
                    stats.bump_membership_probe();
                    if posting.contains(&r) {
                        in_any = true;
                        break;
                    }
                }
                if !in_any {
                    return false;
                }
            }
            if !p.is_strictly_partial(r, stats) {
                return false;
            }
        }
        true
    };

    match best_driver {
        Driver::SinglePosting(posting, skip_idx) => {
            for &r in range_after(posting, cursor, stats) {
                stats.bump_visited_entry();
                if check_candidate(r, Some(skip_idx), false, stats) {
                    return Some(r);
                }
            }
            None
        }
        Driver::AllMembers => {
            for &r in range_after(&eval.partition.members, cursor, stats) {
                stats.bump_visited_entry();
                if check_candidate(r, None, false, stats) {
                    return Some(r);
                }
            }
            None
        }
        Driver::PartialUnion(p_idx) => {
            let p = eval.fields[p_idx].partial.as_ref().expect("checked");
            // K-way ordered merge over `p.present_postings` starting strictly after `cursor`.
            let mut iters: Vec<_> = p
                .present_postings
                .iter()
                .map(|set| range_after(set, cursor, stats).peekable())
                .collect();
            loop {
                let mut next_ref: Option<FilterRef> = None;
                for iter in &mut iters {
                    if let Some(&&r) = iter.peek() {
                        next_ref = Some(next_ref.map_or(r, |cur| cur.min(r)));
                    }
                }
                let r = next_ref?;
                // Advance all iterators currently at `r` (deduplicating union).
                for iter in &mut iters {
                    if iter.peek().is_some_and(|&&v| v == r) {
                        iter.next();
                    }
                }
                stats.bump_visited_entry();
                if check_candidate(r, None, true, stats) {
                    return Some(r);
                }
            }
        }
    }
}

fn eval_partition_full(
    partition: &AnchorPartition,
    query_fields: &BTreeMap<Field, Vec<FieldValue>>,
    cursor: Option<FilterRef>,
    stats: &mut SearchStats,
) -> Option<FilterRef> {
    let eval = prepare_partition(partition, query_fields)?;
    eval_branch(&eval, None, cursor, stats)
}

fn eval_partition_subtraction(
    partition: &AnchorPartition,
    query_fields: &BTreeMap<Field, Vec<FieldValue>>,
    cursor: Option<FilterRef>,
    stats: &mut SearchStats,
) -> Option<(FilterRef, CoverageMatch)> {
    let eval = prepare_partition(partition, query_fields)?;
    let mut best: Option<(FilterRef, CoverageMatch)> =
        eval_branch(&eval, None, cursor, stats).map(|r| (r, CoverageMatch::Full));
    for (idx, f) in eval.fields.iter().enumerate() {
        if f.partial.is_none() {
            continue;
        }
        if let Some(r) = eval_branch(&eval, Some(idx), cursor, stats)
            && best.is_none_or(|(b_ref, _)| r < b_ref)
        {
            best = Some((r, CoverageMatch::Partial(f.field)));
        }
    }
    best
}
