use std::collections::BTreeSet;

use fava_live::Live;

use crate::filter::FieldValue;
use fava_primitives::{Coordinate, EventId, Kind, PublicKey};

/// What a [`Filter`](crate::Filter) field setter takes: the field's values, plain or live, or a
/// [`LiveQuery`](crate::LiveQuery) the subscription that reads the filter starts.
///
/// A plain value becomes a [`Live`] that never changes. A `Live` is followed, so the field changes
/// when it does. It is implemented for `Live<A>` where `&A` iterates the values (a
/// `Live<BTreeSet<PublicKey>>`, a `Live<Option<PublicKey>>`, a `Live<Vec<Kind>>`), for the field's
/// value type itself, and for `Option`, array, `Vec` and `BTreeSet` of it. String fields also take
/// `&str`, `[&str; N]` and `Vec<&str>`.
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
        FieldValue::Live(self.map(|values| values.into_iter().cloned().collect()))
    }
}

fn fixed<V: Ord + Send + Sync + 'static>(values: impl IntoIterator<Item = V>) -> FieldValue<V> {
    FieldValue::Live(Live::fixed(values.into_iter().collect()))
}

impl<V: Ord + Send + Sync + 'static> Values<V> for Option<V> {
    fn into_field(self) -> FieldValue<V> {
        fixed(self)
    }
}
impl<V: Ord + Send + Sync + 'static, const N: usize> Values<V> for [V; N] {
    fn into_field(self) -> FieldValue<V> {
        fixed(self)
    }
}
impl<V: Ord + Send + Sync + 'static> Values<V> for Vec<V> {
    fn into_field(self) -> FieldValue<V> {
        fixed(self)
    }
}
impl<V: Ord + Send + Sync + 'static> Values<V> for BTreeSet<V> {
    fn into_field(self) -> FieldValue<V> {
        FieldValue::Live(Live::fixed(self))
    }
}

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
impl<const N: usize> Values<String> for [&str; N] {
    fn into_field(self) -> FieldValue<String> {
        fixed(self.map(str::to_owned))
    }
}
impl Values<String> for Vec<&str> {
    fn into_field(self) -> FieldValue<String> {
        fixed(self.into_iter().map(str::to_owned))
    }
}
