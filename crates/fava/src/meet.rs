//! Where inputs meet: a set read together with whether it is current, and the reads that keep
//! two paths from one input from showing different instants of it.
//!
//! A started query is *current* when its observation has delivered the changes for exactly the
//! filters its inputs give now, and every query under it is current. A *meeting point* is a read
//! of two or more inputs that can change (a filter's fields and filters, or the parts of a
//! [`without`](crate::LiveQuery::without)). It reads fresh values only when every query part is
//! current, and otherwise keeps its last whole value. A read of one input that can change reads it
//! directly, because nothing meets there.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use crate::live_query::Bindings;
use fava_live::{Input, Live};
use fava_observations::{Seen, Witnesses};

/// A set and whether it is current.
pub(crate) struct Piece<V> {
    pub(crate) values: Live<BTreeSet<V>>,
    /// Whether `values` reflects every input under it at this instant.
    pub(crate) current: Live<bool>,
    /// What the events that name each of `values` say about it, for a sorted read: a query's own,
    /// or its first part's through a `without` or `intersect`. `None` for a plain or live set.
    pub(crate) seen: Option<Live<BTreeMap<V, Seen>>>,
    /// Exact event identities underlying `seen`, for derived maps and unions.
    pub(crate) witnesses: Option<Live<Witnesses<V>>>,
    /// The identity of the started query this is, so one query held twice counts as one input.
    /// `None` for a plain or live set, each of which is its own input.
    pub(crate) query: Option<(usize, usize)>,
    /// Lexical dependencies of this result, without capturing an unrelated operation.
    pub(crate) bindings: Arc<Bindings>,
}

impl<V> Clone for Piece<V> {
    fn clone(&self) -> Self {
        Self {
            values: self.values.clone(),
            current: self.current.clone(),
            seen: self.seen.clone(),
            witnesses: self.witnesses.clone(),
            query: self.query,
            bindings: Arc::clone(&self.bindings),
        }
    }
}

/// The inputs that can change under some pieces, counted so that one query held in two places is
/// one input.
#[derive(Clone, Default)]
pub(crate) struct Moving {
    sets: usize,
    queries: BTreeSet<(usize, usize)>,
}

impl Moving {
    /// One input that is not a query.
    pub(crate) fn one_set() -> Self {
        Self {
            sets: 1,
            queries: BTreeSet::new(),
        }
    }

    pub(crate) fn add(&mut self, other: &Moving) {
        self.sets += other.sets;
        self.queries.extend(other.queries.iter().copied());
    }

    pub(crate) fn count(&self) -> usize {
        self.sets + self.queries.len()
    }
}

impl<V: Ord + Send + Sync + 'static> Piece<V> {
    /// A set that is always current: a plain value, or a live one.
    pub(crate) fn plain(values: Live<BTreeSet<V>>) -> Self {
        Self {
            values,
            current: Live::fixed(true),
            seen: None,
            witnesses: None,
            query: None,
            bindings: Arc::new(Bindings::default()),
        }
    }

    /// The empty set, current: what a stopped query reads as.
    pub(crate) fn empty() -> Self {
        Self::plain(Live::fixed(BTreeSet::new()))
    }
}

impl<V: Ord + Clone + Send + Sync + 'static> Piece<V> {
    /// Membership read from the same frame as its event facts. Native mapped sets deliberately
    /// have a separate, quieter notification source; joining that source with newer witnesses
    /// could otherwise mix revisions during a synchronous wake.
    pub(crate) fn event_values(&self) -> Live<BTreeSet<V>> {
        self.witnesses.as_ref().map_or_else(
            || self.values.clone(),
            |witnesses| witnesses.map(|events| events.keys().cloned().collect()),
        )
    }
}

/// `pieces` with the ones that can never change folded into one fixed set, so a list of a
/// thousand written-out values costs what one set costs.
pub(crate) fn fold_closed<V: Ord + Clone + Send + Sync + 'static>(
    pieces: Vec<Piece<V>>,
) -> Vec<Piece<V>> {
    let (closed, mut open): (Vec<_>, Vec<_>) = pieces
        .into_iter()
        .partition(|piece| piece.values.is_closed() && piece.current.is_closed());
    match closed.len() {
        0 => {}
        1 => open.extend(closed),
        _ => {
            let lives: Vec<Live<BTreeSet<V>>> =
                closed.iter().map(|piece| piece.values.clone()).collect();
            open.push(Piece::plain(Live::fixed(union_of(&lives))));
        }
    }
    open
}

/// How many of `pieces` can change.
pub(crate) fn moving<V>(pieces: &[Piece<V>]) -> Moving {
    let mut moving = Moving::default();
    for piece in pieces.iter().filter(|piece| !piece.values.is_closed()) {
        match piece.query {
            Some(query) => {
                moving.queries.insert(query);
            }
            None => moving.sets += 1,
        }
    }
    moving
}

/// Whether every piece is current.
pub(crate) fn all_current<V: Send + Sync + 'static>(pieces: &[Piece<V>]) -> Live<bool> {
    all_true(pieces.iter().map(|piece| piece.current.clone()).collect())
}

/// Whether every one of `lives` reads true.
pub(crate) fn all_true(lives: Vec<Live<bool>>) -> Live<bool> {
    let inputs: Vec<Input> = lives.iter().map(Input::from).collect();
    Live::derived(inputs, move || lives.iter().all(|live| *live.snapshot()))
}

fn inputs<V: Send + Sync + 'static>(pieces: &[Piece<V>]) -> Vec<Input> {
    pieces
        .iter()
        .flat_map(|piece| [Input::from(&piece.values), Input::from(&piece.current)])
        .collect()
}

/// The union of the pieces' sets, read fresh.
pub(crate) fn union<V: Ord + Clone + Send + Sync + 'static>(
    pieces: &[Piece<V>],
) -> Live<BTreeSet<V>> {
    if let [only] = pieces {
        return only.values.clone();
    }
    let lives: Vec<Live<BTreeSet<V>>> = pieces.iter().map(|piece| piece.values.clone()).collect();
    let inputs: Vec<Input> = lives.iter().map(Input::from).collect();
    Live::derived(inputs, move || union_of(&lives))
}

fn union_of<V: Ord + Clone>(lives: &[Live<BTreeSet<V>>]) -> BTreeSet<V> {
    lives
        .iter()
        .flat_map(|live| live.snapshot().iter().cloned().collect::<Vec<_>>())
        .collect()
}

/// A read of `inputs` that stays on its last whole value while `moving()` is two or more and
/// `whole()` is false. Both and `read` read only `inputs`.
pub(crate) fn gated<T: Clone + Send + Sync + 'static>(
    inputs: Vec<Input>,
    moving: impl Fn() -> usize + Send + Sync + 'static,
    whole: impl Fn() -> bool + Send + Sync + 'static,
    read: impl Fn() -> T + Send + Sync + 'static,
) -> Live<T> {
    // Whether to hold and the value are read in one derived, so fava-live makes the pair one
    // instant: a pair computed across an input change is discarded before `last` sees it.
    let pair = Live::derived(inputs, move || (moving() >= 2 && !whole(), read()));
    let last: Mutex<Option<T>> = Mutex::new(None);
    pair.map(move |(hold, value)| {
        let mut last = last.lock().expect("gated read poisoned");
        match (&*last, hold) {
            (Some(held), true) => held.clone(),
            _ => {
                *last = Some(value.clone());
                value.clone()
            }
        }
    })
}

/// `first` with `rest`'s union applied by `op`: a meeting point of all of them.
pub(crate) fn operate<V: Ord + Clone + Send + Sync + 'static>(
    first: Piece<V>,
    rest: Vec<Piece<V>>,
    op: fn(&BTreeSet<V>, &BTreeSet<V>) -> BTreeSet<V>,
) -> Piece<V> {
    let mut all = vec![first];
    all.extend(fold_closed(rest));
    let current = all_current(&all);
    let first_seen = all[0].seen.clone();
    let first_witnesses = all[0].witnesses.clone();
    let all = Arc::new(all);
    let bindings = Arc::new(Bindings::combine(
        all.iter().map(|piece| piece.bindings.as_ref()),
    ));
    let combined = {
        let all = Arc::clone(&all);
        Arc::new(move || {
            let (first, rest) = all.split_first().expect("a meeting point has a first part");
            let others = union_of(
                &rest
                    .iter()
                    .map(|piece| piece.values.clone())
                    .collect::<Vec<_>>(),
            );
            op(&first.values.snapshot(), &others)
        })
    };
    let moving_now = {
        let all = Arc::clone(&all);
        move || moving(&all).count()
    };
    let is_whole = {
        let current = current.clone();
        move || *current.snapshot()
    };
    let values = gated(inputs(&all), moving_now.clone(), is_whole.clone(), {
        let combined = Arc::clone(&combined);
        move || combined()
    });
    // The receiver's facts about the values that remain, held and released with the set: only a
    // sorted read builds on this, and the derived read computes nothing until it is read.
    let seen = first_seen.map(|first_seen| {
        let combined = Arc::clone(&combined);
        let mut seen_inputs = inputs(&all);
        seen_inputs.push(Input::from(&first_seen));
        gated(seen_inputs, moving_now, is_whole, move || {
            let kept = combined();
            first_seen
                .snapshot()
                .iter()
                .filter(|(value, _)| kept.contains(*value))
                .map(|(value, seen)| (value.clone(), *seen))
                .collect::<BTreeMap<V, Seen>>()
        })
    });
    let witnesses = first_witnesses.map(|first_witnesses| {
        let event_parts: Vec<_> = all
            .iter()
            .map(|part| Piece {
                values: part.event_values(),
                ..part.clone()
            })
            .collect();
        let mut witness_inputs = inputs(&event_parts);
        witness_inputs.push(Input::from(&first_witnesses));
        let all = Arc::clone(&all);
        let current = current.clone();
        gated(
            witness_inputs,
            {
                let all = Arc::clone(&all);
                move || moving(&all).count()
            },
            move || *current.snapshot(),
            move || {
                let (first, rest) = event_parts.split_first().expect("a first part");
                let others = union_of(
                    &rest
                        .iter()
                        .map(|part| part.values.clone())
                        .collect::<Vec<_>>(),
                );
                let kept = op(&first.values.snapshot(), &others);
                first_witnesses
                    .snapshot()
                    .iter()
                    .filter(|(value, _)| kept.contains(*value))
                    .map(|(value, witnesses)| (value.clone(), witnesses.clone()))
                    .collect()
            },
        )
    });
    Piece {
        values,
        current,
        seen,
        witnesses,
        query: None,
        bindings,
    }
}

#[cfg(test)]
mod tests {
    use fava_live::Value;

    use super::*;

    /// A part the test moves by hand: its set and whether it is current.
    struct Part {
        values: Value<BTreeSet<u8>>,
        current: Value<bool>,
    }
    impl Part {
        fn new(values: &[u8]) -> Self {
            Self {
                values: Value::new(values.iter().copied().collect()),
                current: Value::new(true),
            }
        }
        fn piece(&self) -> Piece<u8> {
            Piece {
                values: self.values.live(),
                current: self.current.live(),
                seen: None,
                witnesses: None,
                query: None,
                bindings: Arc::new(Bindings::default()),
            }
        }
        fn move_to(&self, values: &[u8], current: bool) {
            self.values.set(values.iter().copied().collect()).unwrap();
            self.current.set(current).unwrap();
        }
    }
    fn set(values: &[u8]) -> BTreeSet<u8> {
        values.iter().copied().collect()
    }
    fn minus(first: &BTreeSet<u8>, others: &BTreeSet<u8>) -> BTreeSet<u8> {
        first.difference(others).copied().collect()
    }

    #[test]
    fn two_parts_that_change_hold_the_last_whole_set_until_both_are_current() {
        let (follows, mutes) = (Part::new(&[1, 2]), Part::new(&[2]));
        let shown = operate(follows.piece(), vec![mutes.piece()], minus);
        assert_eq!(*shown.values.snapshot(), set(&[1]));

        // The follows part reads the new account at once; the mutes part has not yet.
        follows.move_to(&[3, 2], true);
        mutes.move_to(&[2], false);
        assert_eq!(*shown.values.snapshot(), set(&[1]));
        assert!(!*shown.current.snapshot());

        // The mutes part reads the new account: the set moves once, to the whole new value.
        mutes.move_to(&[3], true);
        assert_eq!(*shown.values.snapshot(), set(&[2]));
        assert!(*shown.current.snapshot());
    }

    #[test]
    fn a_part_that_is_never_current_holds_the_set_while_the_other_keeps_changing() {
        let (follows, mutes) = (Part::new(&[1]), Part::new(&[]));
        let shown = operate(follows.piece(), vec![mutes.piece()], minus);
        assert_eq!(*shown.values.snapshot(), set(&[1]));
        mutes.move_to(&[], false);
        for round in 2..6 {
            follows.move_to(&[1, round], true);
            assert_eq!(*shown.values.snapshot(), set(&[1]));
        }
        mutes.move_to(&[], true);
        assert_eq!(*shown.values.snapshot(), set(&[1, 5]));
    }

    /// Two threads read while a third switches the account: the follows part reads the new
    /// account first, the mutes part later. Account `n` gives both parts `{n}`, so a read that
    /// holds two numbers mixed two accounts.
    #[test]
    fn a_read_on_another_thread_never_shows_two_accounts_mixed() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let (follows, mutes) = (Part::new(&[0]), Part::new(&[0]));
        let shown = operate(follows.piece(), vec![mutes.piece()], |first, others| {
            first.union(others).copied().collect()
        });
        // The first read is the last whole value; a gate holds that, so it is read before the
        // switching starts.
        assert_eq!(shown.values.snapshot().len(), 1);
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while !done.load(Ordering::SeqCst) {
                        let seen = shown.values.snapshot();
                        assert_eq!(seen.len(), 1, "two accounts mixed: {seen:?}");
                    }
                });
            }
            for account in 1..=2000u32 {
                let value = (account % 200) as u8 + 1;
                follows.current.set(false).unwrap();
                mutes.current.set(false).unwrap();
                follows.values.set(set(&[value])).unwrap();
                follows.current.set(true).unwrap();
                std::thread::yield_now();
                mutes.values.set(set(&[value])).unwrap();
                mutes.current.set(true).unwrap();
            }
            done.store(true, Ordering::SeqCst);
        });
    }

    /// Each value of `values` named by one event at `at`.
    fn seen_at(values: &[u8], at: u64) -> BTreeMap<u8, Seen> {
        let at = fava_primitives::Timestamp::from_secs(at);
        let seen = Seen {
            events: 1,
            newest: at,
            oldest: at,
        };
        values.iter().map(|value| (*value, seen)).collect()
    }

    #[test]
    fn the_first_parts_facts_are_held_and_released_with_the_set() {
        let (follows, mutes) = (Part::new(&[1, 2]), Part::new(&[2]));
        let facts = Value::new(seen_at(&[1, 2], 10));
        let first = Piece {
            seen: Some(facts.live()),
            ..follows.piece()
        };
        let shown = operate(first, vec![mutes.piece()], minus);
        let shown_seen = shown.seen.expect("the first part has facts");
        assert_eq!(*shown_seen.snapshot(), seen_at(&[1], 10));

        // The follows part reads the new account at once; the mutes part has not yet.
        follows.move_to(&[3, 2], true);
        facts.set(seen_at(&[3, 2], 20)).unwrap();
        mutes.move_to(&[2], false);
        assert_eq!(*shown_seen.snapshot(), seen_at(&[1], 10));

        // The mutes part reads the new account: the facts move with the set.
        mutes.move_to(&[3], true);
        assert_eq!(*shown_seen.snapshot(), seen_at(&[2], 20));
    }

    #[test]
    fn one_input_that_can_change_is_read_directly_even_when_a_part_is_not_current() {
        // The mutes never change, so nothing meets: the set follows the follows part.
        let (follows, mutes) = (Part::new(&[1]), Piece::plain(Live::fixed(set(&[9]))));
        let shown = operate(follows.piece(), vec![mutes], minus);
        follows.move_to(&[1, 2], false);
        assert_eq!(*shown.values.snapshot(), set(&[1, 2]));
        assert!(!*shown.current.snapshot());
    }
}
