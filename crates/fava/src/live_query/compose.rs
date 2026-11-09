use super::*;

use fava_observations::{Witnesses, seen_from_witnesses};

type Projection<V, W> = BTreeMap<V, BTreeSet<W>>;

pub(super) fn composed<V: Ord + Clone + Send + Sync + 'static>(
    values: Live<BTreeSet<V>>,
    current: Live<bool>,
    witnesses: Option<Live<Witnesses<V>>>,
    bindings: Arc<Bindings>,
) -> Piece<V> {
    let seen = witnesses.as_ref().map(|witnesses| {
        witnesses.map(|witnesses| {
            witnesses
                .iter()
                .filter_map(|(value, events)| {
                    seen_from_witnesses(events).map(|seen| (value.clone(), seen))
                })
                .collect()
        })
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

impl<V: Ord + Clone + Send + Sync + 'static> LiveQuery<V> {
    /// The set union of two live query results. A value or a supporting event reached through
    /// both paths still counts once. Each input keeps its own explicit settings.
    pub fn union(self, other: LiveQuery<V>) -> LiveQuery<V> {
        LiveQuery::new(Config::default(), move |effective, own, nested| {
            let child = (!own.is_empty()).then(|| nested.child(effective));
            let space = child.as_ref().unwrap_or(nested);
            let (mut left, mut right) = (space.started(&self), space.started(&other));
            left.values = left.event_values();
            right.values = right.event_values();
            let current = meet::all_current(&[left.clone(), right.clone()]);
            let all = Arc::new(vec![left, right]);
            let bindings = Arc::new(Bindings::combine(
                all.iter().map(|piece| piece.bindings.as_ref()),
            ));
            let whole = {
                let current = current.clone();
                move || *current.snapshot()
            };
            let moving = {
                let all = Arc::clone(&all);
                move || meet::moving(&all).count()
            };
            let inputs: Vec<Input> = all
                .iter()
                .flat_map(|part| [Input::from(&part.values), Input::from(&part.current)])
                .collect();
            let values = meet::gated(inputs.clone(), moving.clone(), whole.clone(), {
                let all = Arc::clone(&all);
                move || {
                    all.iter()
                        .flat_map(|part| part.values.snapshot().iter().cloned().collect::<Vec<_>>())
                        .collect()
                }
            });
            let witnesses = all.iter().any(|part| part.witnesses.is_some()).then(|| {
                let mut inputs = inputs;
                inputs.extend(
                    all.iter()
                        .filter_map(|part| part.witnesses.as_ref().map(Input::from)),
                );
                let all = Arc::clone(&all);
                meet::gated(inputs, moving, whole, move || {
                    let mut output = Witnesses::new();
                    for part in all.iter() {
                        if let Some(witnesses) = &part.witnesses {
                            for (value, events) in witnesses.snapshot().iter() {
                                output
                                    .entry(value.clone())
                                    .or_default()
                                    .extend(events.iter().map(|(id, at)| (*id, *at)));
                            }
                        }
                    }
                    output
                })
            });
            Started {
                piece: composed(values, current, witnesses, bindings),
                subscriptions: Vec::new(),
                child,
            }
        })
    }

    /// Projects this query's values to another value set. The mapper runs once for each input
    /// value while it remains selected; changing only its event witnesses does not rerun it.
    /// Colliding outputs combine their distinct supporting events.
    pub fn flat_map<W, I>(self, mapper: impl Fn(&V) -> I + Send + Sync + 'static) -> LiveQuery<W>
    where
        W: Ord + Clone + Send + Sync + 'static,
        I: IntoIterator<Item = W>,
    {
        let mapper = Arc::new(move |value: &V| mapper(value).into_iter().collect::<BTreeSet<W>>());
        LiveQuery::new(Config::default(), move |effective, own, nested| {
            let child = (!own.is_empty()).then(|| nested.child(effective));
            let space = child.as_ref().unwrap_or(nested);
            let first = space.started(&self);
            let projection = first.event_values().map({
                let mapper = Arc::clone(&mapper);
                let cache = Mutex::new(Projection::<V, W>::new());
                move |values| {
                    let mut cache = cache.lock().expect("query projection poisoned");
                    cache.retain(|value, _| values.contains(value));
                    for value in values {
                        cache.entry(value.clone()).or_insert_with(|| mapper(value));
                    }
                    cache.clone()
                }
            });
            let values = projection.map(|projection| {
                projection
                    .values()
                    .flat_map(|values| values.iter().cloned())
                    .collect()
            });
            let witnesses = first.witnesses.map(|witnesses| {
                projection.zip(&witnesses).map(|(projection, witnesses)| {
                    let mut output = Witnesses::new();
                    for (input, outputs) in projection.iter() {
                        let Some(events) = witnesses.get(input) else {
                            continue;
                        };
                        for output_value in outputs {
                            output
                                .entry(output_value.clone())
                                .or_default()
                                .extend(events.iter().map(|(id, at)| (*id, *at)));
                        }
                    }
                    output
                })
            });
            Started {
                piece: composed(values, first.current, witnesses, first.bindings),
                subscriptions: Vec::new(),
                child,
            }
        })
    }

    /// Keeps rows whose `key` is selected by `keys`. Both inputs remain live, including changes
    /// to keys that leave a row's original event selected. Only retained rows' events count.
    pub fn intersect_by<K>(
        self,
        keys: impl Values<K>,
        key: impl Fn(&V) -> K + Send + Sync + 'static,
    ) -> LiveQuery<V>
    where
        K: Ord + Clone + Send + Sync + 'static,
    {
        let key = Arc::new(key);
        let key_parts = keys.into_field().0;
        LiveQuery::new(Config::default(), move |effective, own, nested| {
            let child = (!own.is_empty()).then(|| nested.child(effective));
            let space = child.as_ref().unwrap_or(nested);
            // Bind selection dependencies first. A receiver's explicit host settings must not
            // move a captured key query off the discovery context in which it was bound.
            let key_pieces: Vec<_> = pieces(key_parts.clone(), space)
                .into_iter()
                .map(|part| Piece {
                    values: part.event_values(),
                    ..part
                })
                .collect();
            let key_bindings = Arc::new(Bindings::combine(
                key_pieces.iter().map(|part| part.bindings.as_ref()),
            ));
            let keys = Piece {
                values: meet::union(&key_pieces),
                current: meet::all_current(&key_pieces),
                seen: None,
                witnesses: None,
                query: None,
                bindings: key_bindings,
            };
            let left_space = space.child_with_bindings(effective, Arc::clone(&keys.bindings));
            let mut rows = left_space.started(&self);
            rows.values = rows.event_values();
            let bindings = Arc::new(Bindings::combine([
                rows.bindings.as_ref(),
                keys.bindings.as_ref(),
            ]));
            let current = meet::all_true(vec![rows.current.clone(), keys.current.clone()]);
            let mut moving = meet::moving(std::slice::from_ref(&rows));
            moving.add(&meet::moving(&key_pieces));
            let moving = moving.count();
            let inputs = vec![
                Input::from(&rows.values),
                Input::from(&rows.current),
                Input::from(&keys.values),
                Input::from(&keys.current),
            ];
            let kept = Arc::new({
                let (rows, keys, key) =
                    (rows.values.clone(), keys.values.clone(), Arc::clone(&key));
                move || {
                    let selected = keys.snapshot();
                    rows.snapshot()
                        .iter()
                        .filter(|row| selected.contains(&key(row)))
                        .cloned()
                        .collect::<BTreeSet<V>>()
                }
            });
            let whole = {
                let current = current.clone();
                move || *current.snapshot()
            };
            let values = meet::gated(inputs.clone(), move || moving, whole.clone(), {
                let kept = Arc::clone(&kept);
                move || kept()
            });
            let witnesses = rows.witnesses.map(|witnesses| {
                let mut inputs = inputs;
                inputs.push(Input::from(&witnesses));
                meet::gated(
                    inputs,
                    move || moving,
                    whole,
                    move || {
                        let kept = kept();
                        witnesses
                            .snapshot()
                            .iter()
                            .filter(|(row, _)| kept.contains(*row))
                            .map(|(row, events)| (row.clone(), events.clone()))
                            .collect()
                    },
                )
            });
            Started {
                piece: composed(values, current, witnesses, bindings),
                subscriptions: Vec::new(),
                child: Some(child.unwrap_or(left_space)),
            }
        })
    }
}
