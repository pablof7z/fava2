//! Which of a relay's open subscriptions cover a new filter, and how a new
//! filter is folded into a pending one.

use std::collections::{BTreeMap, BTreeSet};

use fava_primitives::{EventId, FilterSnapshot, PublicKey, SingleLetterTag, Timestamp};

/// The `(since, until)` time window of a filter.
pub(crate) type TimeWindow = (Option<Timestamp>, Option<Timestamp>);

/// A set field whose values can be shared between compatible filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Field {
    Ids,
    Authors,
    Kinds,
    Tag(SingleLetterTag),
}

/// One typed value belonging to a [`Field`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum FieldValue {
    Id(EventId),
    Author(PublicKey),
    Kind(u16),
    Tag(String),
}

/// Result of matching an open filter against a coverage query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverageMatch {
    Full,
    Partial(Field),
}

/// Key under which a pending filter can absorb a new filter.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum AbsorbKey {
    Exact(FilterSnapshot),
    Elide(Field, FilterSnapshot),
}

/// Coverage requirements derived once from a requested filter.
pub(crate) enum CoverageQuery {
    /// A filter with `limit`: matches only an equal open filter.
    ExactLimited(FilterSnapshot),
    /// A filter without `limit`: matches open unlimited filters with equal `(since, until)`.
    Unlimited {
        time: TimeWindow,
        /// Present fields on the query filter and their typed values (empty set for explicit empty).
        fields: BTreeMap<Field, Vec<FieldValue>>,
    },
}

impl CoverageQuery {
    pub(crate) fn from_filter(filter: &FilterSnapshot) -> Self {
        if filter.limit.is_some() {
            return Self::ExactLimited(filter.clone());
        }
        let mut field_map = BTreeMap::new();
        if let Some(ids) = &filter.ids {
            field_map.insert(
                Field::Ids,
                ids.iter().copied().map(FieldValue::Id).collect(),
            );
        }
        if let Some(authors) = &filter.authors {
            field_map.insert(
                Field::Authors,
                authors.iter().copied().map(FieldValue::Author).collect(),
            );
        }
        if let Some(kinds) = &filter.kinds {
            field_map.insert(
                Field::Kinds,
                kinds.iter().copied().map(FieldValue::Kind).collect(),
            );
        }
        for (&tag, values) in &filter.generic_tags {
            field_map.insert(
                Field::Tag(tag),
                values.iter().cloned().map(FieldValue::Tag).collect(),
            );
        }
        Self::Unlimited {
            time: time_window(filter),
            fields: field_map,
        }
    }
}

pub(crate) fn time_window(filter: &FilterSnapshot) -> TimeWindow {
    (filter.since, filter.until)
}

/// First present set field in `Field` order (including explicitly empty fields).
pub(crate) fn first_present_field(filter: &FilterSnapshot) -> Option<Field> {
    if filter.ids.is_some() {
        return Some(Field::Ids);
    }
    if filter.authors.is_some() {
        return Some(Field::Authors);
    }
    if filter.kinds.is_some() {
        return Some(Field::Kinds);
    }
    filter.generic_tags.keys().next().copied().map(Field::Tag)
}

/// Visits every present field and its typed values on `filter`.
pub(crate) fn for_each_field_values(
    filter: &FilterSnapshot,
    mut visit: impl FnMut(Field, Vec<FieldValue>),
) {
    if let Some(ids) = &filter.ids {
        visit(
            Field::Ids,
            ids.iter().copied().map(FieldValue::Id).collect(),
        );
    }
    if let Some(authors) = &filter.authors {
        visit(
            Field::Authors,
            authors.iter().copied().map(FieldValue::Author).collect(),
        );
    }
    if let Some(kinds) = &filter.kinds {
        visit(
            Field::Kinds,
            kinds.iter().copied().map(FieldValue::Kind).collect(),
        );
    }
    for (&tag, values) in &filter.generic_tags {
        visit(
            Field::Tag(tag),
            values.iter().cloned().map(FieldValue::Tag).collect(),
        );
    }
}

/// All absorption keys for `filter`: always `Exact`, plus one `Elide(field, without)` per
/// present field when `filter.limit.is_none()`.
pub(crate) fn absorb_keys(filter: &FilterSnapshot) -> Vec<AbsorbKey> {
    let mut keys = Vec::new();
    keys.push(AbsorbKey::Exact(filter.clone()));
    if filter.limit.is_none() {
        for field in fields(filter) {
            keys.push(AbsorbKey::Elide(field, without(filter, field)));
        }
    }
    keys
}

/// Unions `added`'s values for `field` into `target` (both must have `field` present).
pub(crate) fn union_field(target: &mut FilterSnapshot, added: &FilterSnapshot, field: Field) {
    match field {
        Field::Ids => {
            if let (Some(old), Some(new)) = (target.ids.as_mut(), added.ids.as_ref()) {
                old.extend(new.iter().copied());
            }
        }
        Field::Authors => {
            if let (Some(old), Some(new)) = (target.authors.as_mut(), added.authors.as_ref()) {
                old.extend(new.iter().copied());
            }
        }
        Field::Kinds => {
            if let (Some(old), Some(new)) = (target.kinds.as_mut(), added.kinds.as_ref()) {
                old.extend(new.iter().copied());
            }
        }
        Field::Tag(tag) => {
            if let (Some(old), Some(new)) = (
                target.generic_tags.get_mut(&tag),
                added.generic_tags.get(&tag),
            ) {
                old.extend(new.iter().cloned());
            }
        }
    }
}

/// Removes the values of `field` shared with `open` from `rest`, returning whether `rest`'s
/// value set on `field` is now empty.
pub(crate) fn subtract_field(
    rest: &mut FilterSnapshot,
    open: &FilterSnapshot,
    field: Field,
) -> bool {
    match field {
        Field::Ids => {
            let open_vals = open.ids.as_ref().expect("open ids");
            let values = rest.ids.as_mut().expect("rest ids");
            values.retain(|value| !open_vals.contains(value));
            values.is_empty()
        }
        Field::Authors => {
            let open_vals = open.authors.as_ref().expect("open authors");
            let values = rest.authors.as_mut().expect("rest authors");
            values.retain(|value| !open_vals.contains(value));
            values.is_empty()
        }
        Field::Kinds => {
            let open_vals = open.kinds.as_ref().expect("open kinds");
            let values = rest.kinds.as_mut().expect("rest kinds");
            values.retain(|value| !open_vals.contains(value));
            values.is_empty()
        }
        Field::Tag(tag) => {
            let open_vals = open.generic_tags.get(&tag).expect("open tag");
            let values = rest.generic_tags.get_mut(&tag).expect("rest tag");
            values.retain(|value| !open_vals.contains(value));
            values.is_empty()
        }
    }
}

pub(crate) fn fields(filter: &FilterSnapshot) -> Vec<Field> {
    let mut fields = Vec::new();
    if filter.ids.is_some() {
        fields.push(Field::Ids);
    }
    if filter.authors.is_some() {
        fields.push(Field::Authors);
    }
    if filter.kinds.is_some() {
        fields.push(Field::Kinds);
    }
    fields.extend(filter.generic_tags.keys().copied().map(Field::Tag));
    fields
}

fn all_fields(left: &FilterSnapshot, right: &FilterSnapshot) -> BTreeSet<Field> {
    fields(left).into_iter().chain(fields(right)).collect()
}

fn without(filter: &FilterSnapshot, field: Field) -> FilterSnapshot {
    let mut rest = filter.clone();
    match field {
        Field::Ids => rest.ids = None,
        Field::Authors => rest.authors = None,
        Field::Kinds => rest.kinds = None,
        Field::Tag(tag) => {
            rest.generic_tags.remove(&tag);
        }
    }
    rest
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Values {
    Ids(BTreeSet<EventId>),
    Authors(BTreeSet<PublicKey>),
    Kinds(BTreeSet<u16>),
    Tag(SingleLetterTag, BTreeSet<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Cover {
    All,
    Values(Values),
    Nothing,
}

/// How much of one field's values in the new filter the open filter has.
#[derive(PartialEq, Eq)]
enum Overlap {
    /// Every new value is in the open filter.
    Whole,
    /// Some new values are in the open filter and some are not.
    Partial,
    /// None is.
    Disjoint,
}

fn intersect<T: Ord + Clone>(
    open: Option<&BTreeSet<T>>,
    new: Option<&BTreeSet<T>>,
) -> Option<(BTreeSet<T>, Overlap)> {
    let (open, new) = (open?, new?);
    let common: BTreeSet<T> = open.intersection(new).cloned().collect();
    let overlap = if common.len() == new.len() {
        Overlap::Whole
    } else if common.is_empty() {
        Overlap::Disjoint
    } else {
        Overlap::Partial
    };
    Some((common, overlap))
}

/// The values the two filters share on `field`, and how much of the new
/// filter's values they are. `None` when the new filter does not constrain a
/// field the open one does: it asks for every value there.
fn common_values(
    open: &FilterSnapshot,
    new: &FilterSnapshot,
    field: Field,
) -> Option<(Values, Overlap)> {
    match field {
        Field::Ids => intersect(open.ids.as_ref(), new.ids.as_ref())
            .map(|(values, overlap)| (Values::Ids(values), overlap)),
        Field::Authors => intersect(open.authors.as_ref(), new.authors.as_ref())
            .map(|(values, overlap)| (Values::Authors(values), overlap)),
        Field::Kinds => intersect(open.kinds.as_ref(), new.kinds.as_ref())
            .map(|(values, overlap)| (Values::Kinds(values), overlap)),
        Field::Tag(tag) => intersect(open.generic_tags.get(&tag), new.generic_tags.get(&tag))
            .map(|(values, overlap)| (Values::Tag(tag, values), overlap)),
    }
}

/// How much of `new` an open relay subscription's filter covers. The open
/// filter covers all of it when every field it constrains is constrained by
/// the new one to a subset of its values; `since` and `until` must be equal
/// and neither may have a `limit` unless the filters are equal. When exactly
/// one constrained field overlaps only partly, the shared values of that
/// field are covered and the rest is not.
pub(super) fn covers(open: &FilterSnapshot, new: &FilterSnapshot) -> Cover {
    if open == new {
        return Cover::All;
    }
    if open.limit.is_some()
        || new.limit.is_some()
        || open.since != new.since
        || open.until != new.until
    {
        return Cover::Nothing;
    }
    let mut partial = None;
    for field in fields(open) {
        match common_values(open, new, field) {
            Some((_, Overlap::Whole)) => {}
            Some((values, Overlap::Partial)) if partial.is_none() => partial = Some(values),
            _ => return Cover::Nothing,
        }
    }
    partial.map_or(Cover::All, Cover::Values)
}

/// Removes covered values and returns whether the filter is now fully covered.
pub(super) fn subtract(filter: &mut FilterSnapshot, covered: &Values) -> bool {
    match covered {
        Values::Ids(covered) => {
            let values = filter.ids.as_mut().expect("covered ids");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
        Values::Authors(covered) => {
            let values = filter.authors.as_mut().expect("covered authors");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
        Values::Kinds(covered) => {
            let values = filter.kinds.as_mut().expect("covered kinds");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
        Values::Tag(tag, covered) => {
            let values = filter.generic_tags.get_mut(tag).expect("covered tag");
            values.retain(|value| !covered.contains(value));
            values.is_empty()
        }
    }
}

/// Absorbs `new` into an equal pending filter, or one differing in one set field.
pub(super) fn absorb(pending: &mut FilterSnapshot, new: &FilterSnapshot) -> bool {
    if pending == new {
        return true;
    }
    if pending.limit.is_some() || new.limit.is_some() {
        return false;
    }
    for field in all_fields(pending, new) {
        if without(pending, field) != without(new, field) {
            continue;
        }
        let absorbed = match field {
            Field::Ids => pending
                .ids
                .as_mut()
                .zip(new.ids.as_ref())
                .is_some_and(|(old, added)| {
                    old.extend(added.iter().cloned());
                    true
                }),
            Field::Authors => pending
                .authors
                .as_mut()
                .zip(new.authors.as_ref())
                .is_some_and(|(old, added)| {
                    old.extend(added.iter().cloned());
                    true
                }),
            Field::Kinds => {
                pending
                    .kinds
                    .as_mut()
                    .zip(new.kinds.as_ref())
                    .is_some_and(|(old, added)| {
                        old.extend(added.iter().cloned());
                        true
                    })
            }
            Field::Tag(tag) => pending
                .generic_tags
                .get_mut(&tag)
                .zip(new.generic_tags.get(&tag))
                .is_some_and(|(old, added)| {
                    old.extend(added.iter().cloned());
                    true
                }),
        };
        if absorbed {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use fava_primitives::{KIND_METADATA, KIND_TEXT_NOTE, Timestamp};

    use super::*;

    fn ids() -> (EventId, EventId, EventId) {
        (
            EventId::from_byte_array([1; 32]),
            EventId::from_byte_array([2; 32]),
            EventId::from_byte_array([3; 32]),
        )
    }

    fn authors() -> (PublicKey, PublicKey, PublicKey) {
        (
            PublicKey::from_byte_array([1; 32]),
            PublicKey::from_byte_array([2; 32]),
            PublicKey::from_byte_array([3; 32]),
        )
    }

    #[test]
    fn covers_equal_filters_with_limit() {
        let filter = FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(20);
        assert_eq!(covers(&filter, &filter), Cover::All);
    }

    #[test]
    fn covers_nothing_with_unequal_limits() {
        let open = FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(20);
        let new = FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(21);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_when_equal_limits_have_differing_values() {
        let (alice, bob, _) = authors();
        let open = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .authors([alice, bob])
            .limit(20);
        let new = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(bob)
            .limit(20);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn absorb_joins_filters_that_differ_in_one_set_field() {
        let (alice, bob, _) = authors();
        let mut pending = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
        let new = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(bob);
        assert!(absorb(&mut pending, &new));
        assert_eq!(
            pending,
            FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .authors([alice, bob])
        );
    }

    #[test]
    fn absorb_never_joins_filters_with_a_limit() {
        // One limit of 20 over both authors would be 20 events in total instead of 20 each.
        let (alice, bob, _) = authors();
        let limited = |author| {
            FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .author(author)
                .limit(20)
        };
        let mut pending = limited(alice);
        assert!(!absorb(&mut pending, &limited(bob)));
        assert_eq!(pending, limited(alice));
        let mut unlimited = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
        assert!(!absorb(&mut unlimited, &limited(bob)));
        let mut limited_pending = limited(alice);
        assert!(!absorb(
            &mut limited_pending,
            &FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(bob)
        ));
    }

    #[test]
    fn covers_ids_for_superset_and_partial_overlap() {
        let (a, b, c) = ids();
        let open = FilterSnapshot::new().ids([a, b]);
        assert_eq!(covers(&open, &FilterSnapshot::new().id(b)), Cover::All);
        assert_eq!(
            covers(&open, &FilterSnapshot::new().ids([b, c])),
            Cover::Values(Values::Ids(BTreeSet::from([b])))
        );
    }

    #[test]
    fn covers_authors_for_superset_and_partial_overlap() {
        let (alice, bob, carol) = authors();
        let open = FilterSnapshot::new().authors([alice, bob]);
        assert_eq!(
            covers(&open, &FilterSnapshot::new().author(bob)),
            Cover::All
        );
        assert_eq!(
            covers(&open, &FilterSnapshot::new().authors([bob, carol])),
            Cover::Values(Values::Authors(BTreeSet::from([bob])))
        );
    }

    #[test]
    fn covers_kinds_for_superset_and_partial_overlap() {
        let open = FilterSnapshot::new().kinds([KIND_METADATA, KIND_TEXT_NOTE]);
        assert_eq!(
            covers(&open, &FilterSnapshot::new().kind(KIND_TEXT_NOTE)),
            Cover::All
        );
        assert_eq!(
            covers(&open, &FilterSnapshot::new().kinds([KIND_TEXT_NOTE, 7])),
            Cover::Values(Values::Kinds(BTreeSet::from([KIND_TEXT_NOTE])))
        );
    }

    #[test]
    fn covers_tag_values_for_superset_and_partial_overlap() {
        let tag = SingleLetterTag::LOWERCASE_E;
        let open = FilterSnapshot::new().custom_tags(tag, ["a", "b"]);
        assert_eq!(
            covers(&open, &FilterSnapshot::new().custom_tag(tag, "b")),
            Cover::All
        );
        assert_eq!(
            covers(&open, &FilterSnapshot::new().custom_tags(tag, ["b", "c"])),
            Cover::Values(Values::Tag(tag, BTreeSet::from(["b".into()])))
        );
    }

    #[test]
    fn covers_nothing_when_another_set_constraint_is_missing() {
        let (alice, bob, _) = authors();
        let open = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .authors([alice, bob]);
        let new = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_with_different_since() {
        let (alice, _, _) = authors();
        let open = FilterSnapshot::new().author(alice);
        let new = FilterSnapshot::new()
            .author(alice)
            .since(Timestamp::from_secs(1));
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_with_different_until() {
        let (alice, _, _) = authors();
        let open = FilterSnapshot::new().author(alice);
        let new = FilterSnapshot::new()
            .author(alice)
            .until(Timestamp::from_secs(1));
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_when_two_set_fields_differ() {
        let (alice, bob, _) = authors();
        let open = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
        let new = FilterSnapshot::new()
            .kinds([KIND_TEXT_NOTE, 7])
            .authors([alice, bob]);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_a_narrower_filter_that_adds_a_constraint() {
        let (alice, _, _) = authors();
        let open = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        let new = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
        assert_eq!(covers(&open, &new), Cover::All);
    }

    #[test]
    fn covers_a_subset_on_every_constrained_field() {
        let (alice, bob, _) = authors();
        let open = FilterSnapshot::new()
            .kinds([KIND_METADATA, KIND_TEXT_NOTE])
            .authors([alice, bob]);
        let new = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
        assert_eq!(covers(&open, &new), Cover::All);
    }

    #[test]
    fn covers_the_shared_part_of_one_field_when_others_are_contained() {
        let (alice, bob, carol) = authors();
        let open = FilterSnapshot::new()
            .kinds([KIND_METADATA, KIND_TEXT_NOTE])
            .authors([alice, bob]);
        let new = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .authors([bob, carol])
            .hashtag("fava");
        assert_eq!(
            covers(&open, &new),
            Cover::Values(Values::Authors(BTreeSet::from([bob])))
        );
    }

    #[test]
    fn covers_nothing_when_a_field_is_disjoint_beside_a_contained_one() {
        let (alice, bob, _) = authors();
        let open = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
        let new = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(bob);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_with_equal_limits_only_when_filters_differ() {
        let open = FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(20);
        let new = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .hashtag("fava")
            .limit(20);
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_nothing_when_since_or_until_differ_on_a_superset() {
        let (alice, _, _) = authors();
        let open = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .since(Timestamp::from_secs(1));
        let new = FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice);
        assert_eq!(covers(&open, &new), Cover::Nothing);
        let open = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
        let new = FilterSnapshot::new()
            .kind(KIND_TEXT_NOTE)
            .author(alice)
            .until(Timestamp::from_secs(9));
        assert_eq!(covers(&open, &new), Cover::Nothing);
    }

    #[test]
    fn covers_a_superset_with_equal_since_and_until() {
        let (alice, _, _) = authors();
        let window = |filter: FilterSnapshot| {
            filter
                .since(Timestamp::from_secs(1))
                .until(Timestamp::from_secs(9))
        };
        let open = window(FilterSnapshot::new().kind(KIND_TEXT_NOTE));
        let new = window(FilterSnapshot::new().kind(KIND_TEXT_NOTE).author(alice));
        assert_eq!(covers(&open, &new), Cover::All);
    }

    #[test]
    fn covers_nothing_for_an_empty_intersection() {
        let (a, b, _) = ids();
        assert_eq!(
            covers(&FilterSnapshot::new().id(a), &FilterSnapshot::new().id(b)),
            Cover::Nothing
        );
    }
}
