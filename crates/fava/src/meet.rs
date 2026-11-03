//! Where inputs meet: a set read together with whether it is current, and the reads that keep
//! two paths from one input from showing different instants of it.
//!
//! A started query is *current* when its observation has delivered the changes for exactly the
//! filters its inputs give now, and every query under it is current. A *meeting point* is a read
//! of two or more inputs that can change (a filter's fields and filters, or the parts of a
//! [`without`](crate::LiveQuery::without)). It reads fresh values only when every query part is
//! current, and otherwise keeps its last whole value. A read of one input that can change reads it
//! directly, because nothing meets there.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use fava_live::{Input, Live};

/// A set and whether it is current.
pub(crate) struct Piece<V> {
    pub(crate) values: Live<BTreeSet<V>>,
    /// Whether `values` reflects every input under it at this instant.
    pub(crate) current: Live<bool>,
}

impl<V> Clone for Piece<V> {
    fn clone(&self) -> Self {
        Self {
            values: self.values.clone(),
            current: self.current.clone(),
        }
    }
}

impl<V: Ord + Send + Sync + 'static> Piece<V> {
    /// A set that is always current: a plain value, or a live one.
    pub(crate) fn plain(values: Live<BTreeSet<V>>) -> Self {
        Self {
            values,
            current: Live::fixed(true),
        }
    }

    /// The empty set, current: what a stopped query reads as.
    pub(crate) fn empty() -> Self {
        Self::plain(Live::fixed(BTreeSet::new()))
    }
}

/// How many of `pieces` can change.
pub(crate) fn moving<V>(pieces: &[Piece<V>]) -> usize {
    pieces
        .iter()
        .filter(|piece| !piece.values.is_closed())
        .count()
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
    // Held across the read, so a later read never stores an older value over a newer one.
    let last: Mutex<Option<T>> = Mutex::new(None);
    Live::derived(inputs, move || {
        let mut last = last.lock().expect("gated read poisoned");
        if moving() >= 2
            && !whole()
            && let Some(held) = &*last
        {
            return held.clone();
        }
        let value = read();
        *last = Some(value.clone());
        value
    })
}

/// `first` with `rest`'s union applied by `op`: a meeting point of all of them.
pub(crate) fn operate<V: Ord + Clone + Send + Sync + 'static>(
    first: Piece<V>,
    rest: Vec<Piece<V>>,
    op: fn(&BTreeSet<V>, &BTreeSet<V>) -> BTreeSet<V>,
) -> Piece<V> {
    let mut all = vec![first];
    all.extend(rest);
    let current = all_current(&all);
    let values = gated(
        inputs(&all),
        {
            let all = all.clone();
            move || moving(&all)
        },
        {
            let current = current.clone();
            move || *current.snapshot()
        },
        {
            let all = Arc::new(all);
            move || {
                let (first, rest) = all.split_first().expect("a meeting point has a first part");
                let others = union_of(
                    &rest
                        .iter()
                        .map(|piece| piece.values.clone())
                        .collect::<Vec<_>>(),
                );
                op(&first.values.snapshot(), &others)
            }
        },
    );
    Piece { values, current }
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
