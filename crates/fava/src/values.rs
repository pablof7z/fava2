use std::collections::BTreeSet;

use fava_live::Live;

use crate::filter::{FieldValue, Part};
use fava_primitives::{Coordinate, EventId, Kind, PublicKey};

/// What a [`Filter`](crate::Filter) field setter takes: a list of parts, and the field's set is
/// their union. A part is the field's values plain or live, or a [`LiveQuery`](crate::LiveQuery)
/// the subscription that reads the filter starts. The same list goes to
/// [`LiveQuery::without`](crate::LiveQuery::without) and
/// [`LiveQuery::intersect`](crate::LiveQuery::intersect).
///
/// A plain value becomes a [`Live`] that never changes. A `Live` is followed, so the field changes
/// when it does. A part is implemented for `Live<A>` where `&A` iterates the values (a
/// `Live<BTreeSet<PublicKey>>`, a `Live<Option<PublicKey>>`, a `Live<Vec<Kind>>`), for the field's
/// value type itself (string fields also take `&str`), for `Option` and `BTreeSet` of it, and for
/// a `LiveQuery`.
///
/// Parts of one type go in an array or a `Vec`; parts of different types go in a tuple (up to 8):
///
/// ```no_run
/// # use fava::{Fava, Filter};
/// # use fava_primitives::PublicKey;
/// # fn demo(fava: Fava, pablo: PublicKey, alice: PublicKey) {
/// Filter::new().authors([alice, pablo]);
/// Filter::new().authors((fava.current_pubkey(), pablo)); // a live value and a fixed one
/// # }
/// ```
///
/// An empty set is `BTreeSet::new()`: `[]` has no element type to infer.
pub trait Values<V> {
    /// The values as a filter field holds them.
    fn into_field(self) -> FieldValue<V>;
}

impl<A, V> Values<V> for Live<A>
where
    A: Send + Sync + 'static,
    V: Ord + Clone + Send + Sync + 'static,
    for<'a> &'a A: IntoIterator<Item = &'a V>,
{
    fn into_field(self) -> FieldValue<V> {
        FieldValue(vec![Part::Live(
            self.map(|values| values.into_iter().cloned().collect()),
        )])
    }
}

fn fixed<V: Ord + Send + Sync + 'static>(values: impl IntoIterator<Item = V>) -> FieldValue<V> {
    FieldValue(vec![Part::Live(Live::fixed(values.into_iter().collect()))])
}

impl<V: Ord + Send + Sync + 'static> Values<V> for Option<V> {
    fn into_field(self) -> FieldValue<V> {
        fixed(self)
    }
}
impl<V: Ord + Send + Sync + 'static> Values<V> for BTreeSet<V> {
    fn into_field(self) -> FieldValue<V> {
        FieldValue(vec![Part::Live(Live::fixed(self))])
    }
}
impl<V, T: Values<V>, const N: usize> Values<V> for [T; N] {
    fn into_field(self) -> FieldValue<V> {
        FieldValue(
            self.into_iter()
                .flat_map(|part| part.into_field().0)
                .collect(),
        )
    }
}
impl<V, T: Values<V>> Values<V> for Vec<T> {
    fn into_field(self) -> FieldValue<V> {
        FieldValue(
            self.into_iter()
                .flat_map(|part| part.into_field().0)
                .collect(),
        )
    }
}

macro_rules! tuple {
    ($($part:ident),+) => {
        impl<V, $($part: Values<V>),+> Values<V> for ($($part,)+) {
            #[allow(non_snake_case)]
            fn into_field(self) -> FieldValue<V> {
                let ($($part,)+) = self;
                let mut parts = Vec::new();
                $(parts.extend($part.into_field().0);)+
                FieldValue(parts)
            }
        }
    };
}
tuple!(A);
tuple!(A, B);
tuple!(A, B, C);
tuple!(A, B, C, D);
tuple!(A, B, C, D, E);
tuple!(A, B, C, D, E, F);
tuple!(A, B, C, D, E, F, G);
tuple!(A, B, C, D, E, F, G, H);

// A blanket `impl<V> Values<V> for V` would overlap with the `Live` impl (E0119), so the single
// value is implemented for each field type.
macro_rules! single {
    ($($value:ty),*) => {$(
        impl Values<$value> for $value {
            fn into_field(self) -> FieldValue<$value> {
                fixed([self])
            }
        }
    )*};
}
single!(PublicKey, EventId, Kind, Coordinate, String);

impl Values<String> for &str {
    fn into_field(self) -> FieldValue<String> {
        fixed([self.to_owned()])
    }
}
