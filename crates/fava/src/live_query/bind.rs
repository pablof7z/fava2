use super::*;
use fava_observations::Witnesses;
use fava_primitives::{EventId, Timestamp};

type Events = BTreeMap<EventId, Timestamp>;
type Row<V, O> = (V, O, Events);
type ChildFactory<V, W> = dyn Fn(&V) -> SortedQuery<W> + Send + Sync;
type Project<V, W, O> = dyn Fn(&V, Option<&W>) -> O + Send + Sync;

struct Child<V, W, O> {
    space: Arc<NestedQueries>,
    _query: SortedQuery<W>,
    row: Live<Row<V, O>>,
    current: Live<bool>,
}

struct Enrichment<V, W, O> {
    parent: Piece<V>,
    space: Weak<NestedQueries>,
    config: Config,
    factory: Arc<ChildFactory<V, W>>,
    project: Arc<Project<V, W, O>>,
    children: Mutex<BTreeMap<V, Child<V, W, O>>>,
    rows: Value<Vec<Live<Row<V, O>>>>,
    currents: Value<Vec<Live<bool>>>,
    reconciled: Value<BTreeSet<V>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    stopped: AtomicBool,
}

impl<V, W, O> Stop for Enrichment<V, W, O>
where
    V: Send + Sync,
    W: Send + Sync,
    O: Send + Sync,
{
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(task) = self.task.lock().expect("bound query task poisoned").take() {
            task.abort();
        }
        self.rows.close();
        self.currents.close();
        self.reconciled.close();
    }
}

impl<V, W, O> Drop for Enrichment<V, W, O> {
    fn drop(&mut self) {
        if let Some(task) = self
            .task
            .get_mut()
            .expect("bound query task poisoned")
            .take()
        {
            task.abort();
        }
        let parent = self.space.upgrade();
        for child in self
            .children
            .get_mut()
            .expect("bound children poisoned")
            .values()
        {
            if let Some(parent) = &parent {
                parent.remove_child(&child.space);
            } else {
                child.space.stop();
            }
        }
    }
}

impl<V, W, O> Enrichment<V, W, O>
where
    V: Ord + Clone + Send + Sync + 'static,
    W: Ord + Clone + Send + Sync + 'static,
    O: Ord + Clone + Send + Sync + 'static,
{
    fn reconcile(&self) {
        if self.stopped.load(Ordering::SeqCst) || !*self.parent.current.snapshot() {
            return;
        }
        let Some(space) = self.space.upgrade() else {
            return;
        };
        if space.stopped.load(Ordering::SeqCst) {
            return;
        }
        let values = self.parent.values.snapshot();
        let mut children =
            std::mem::take(&mut *self.children.lock().expect("bound children poisoned"));
        let removed: Vec<_> = children
            .keys()
            .filter(|value| !values.contains(*value))
            .cloned()
            .collect();
        let changed =
            !removed.is_empty() || values.iter().any(|value| !children.contains_key(value));
        for value in removed {
            if let Some(child) = children.remove(&value) {
                space.remove_child(&child.space);
            }
        }
        for value in values.iter() {
            if children.contains_key(value) {
                continue;
            }
            let query = (self.factory)(value);
            let child_space =
                space.child_with_bindings(&self.config, Arc::clone(&self.parent.bindings));
            let piece = child_space.started(&query.query);
            let witnesses = piece
                .witnesses
                .unwrap_or_else(|| Live::fixed(Witnesses::new()));
            let seen = witnesses.map(|witnesses| {
                witnesses
                    .iter()
                    .filter_map(|(value, events)| {
                        fava_observations::seen_from_witnesses(events)
                            .map(|seen| (value.clone(), seen))
                    })
                    .collect()
            });
            let row = Live::derived([Input::from(&seen), Input::from(&witnesses)], {
                let value = value.clone();
                let by = query.by;
                let project = Arc::clone(&self.project);
                let cache = Mutex::new(None::<(Option<W>, O)>);
                move || {
                    let ordered = by.order(&seen.snapshot());
                    let first = ordered.first().map(|(value, _)| value.clone());
                    let output = {
                        let mut cache = cache.lock().expect("bound projection poisoned");
                        if !cache
                            .as_ref()
                            .is_some_and(|(previous, _)| previous == &first)
                        {
                            *cache = Some((first.clone(), project(&value, first.as_ref())));
                        }
                        cache
                            .as_ref()
                            .expect("a bound projection is initialized")
                            .1
                            .clone()
                    };
                    let child_events = first
                        .and_then(|first| witnesses.snapshot().get(&first).cloned())
                        .unwrap_or_default();
                    (value.clone(), output, child_events)
                }
            });
            children.insert(
                value.clone(),
                Child {
                    space: child_space,
                    _query: query,
                    row,
                    current: piece.current,
                },
            );
        }
        if changed {
            // Update `currents` before `rows` so `meet::gated` sees the new moving count on
            // `0 -> N` transitions and cannot transiently release un-current child rows.
            let _ = self.currents.set(
                children
                    .values()
                    .map(|child| child.current.clone())
                    .collect(),
            );
            let _ = self
                .rows
                .set(children.values().map(|child| child.row.clone()).collect());
        }
        *self.children.lock().expect("bound children poisoned") = children;
        if self.reconciled.snapshot().as_ref() != values.as_ref() {
            let _ = self.reconciled.set((*values).clone());
        }
    }
}

impl<V: Ord + Clone + Send + Sync + 'static> LiveQuery<V> {
    /// Enriches each selected row with the first value of an ordered child query, or `None` if
    /// that child is empty. Unchanged rows keep their child; removed rows release only that
    /// child's owned demand. Captured upstream dependencies retain their discovery context.
    pub fn bind_first<W, O>(
        self,
        child: impl Fn(&V) -> SortedQuery<W> + Send + Sync + 'static,
        project: impl Fn(&V, Option<&W>) -> O + Send + Sync + 'static,
    ) -> LiveQuery<O>
    where
        W: Ord + Clone + Send + Sync + 'static,
        O: Ord + Clone + Send + Sync + 'static,
    {
        let (factory, project) = (Arc::new(child), Arc::new(project));
        LiveQuery::new(Config::default(), move |effective, own, nested| {
            let child_space = (!own.is_empty()).then(|| nested.child(effective));
            let space = child_space.as_ref().unwrap_or(nested);
            let mut parent = space.started(&self);
            parent.values = parent.event_values();
            let runtime = Arc::new(Enrichment {
                parent: parent.clone(),
                space: Arc::downgrade(space),
                config: effective.clone(),
                factory: factory.clone(),
                project: project.clone(),
                children: Mutex::new(BTreeMap::new()),
                rows: Value::new(Vec::new()),
                currents: Value::new(Vec::new()),
                reconciled: Value::new(BTreeSet::new()),
                task: Mutex::new(None),
                stopped: AtomicBool::new(false),
            });
            let control: Arc<dyn Stop> = runtime.clone();
            {
                let mut controls = space.controls.lock().expect("query controls poisoned");
                controls.retain(|control| control.strong_count() > 0);
                controls.push(Arc::downgrade(&control));
            }
            let input = Live::derived(
                [Input::from(&parent.values), Input::from(&parent.current)],
                || (),
            );
            let mut changes = input.changes();
            // Listen before child construction so a parent change during initial startup is
            // still pending when the reconciliation task begins.
            runtime.reconcile();
            let weak = Arc::downgrade(&runtime);
            *runtime.task.lock().expect("bound query task poisoned") =
                Some(tokio::spawn(async move {
                    loop {
                        if changes.changed().await.is_err() {
                            break;
                        }
                        let Some(runtime) = weak.upgrade() else { break };
                        runtime.reconcile();
                    }
                }));
            let rows = runtime.rows.live().all();
            let currents = runtime.currents.live().all();
            let reconciled = runtime.reconciled.live();
            let current = Live::derived(
                [
                    Input::from(&parent.current),
                    Input::from(&parent.values),
                    Input::from(&reconciled),
                    Input::from(&currents),
                ],
                {
                    let parent_current = parent.current.clone();
                    let parent_values = parent.values.clone();
                    let currents = currents.clone();
                    move || {
                        *parent_current.snapshot()
                            && parent_values.snapshot().as_ref() == reconciled.snapshot().as_ref()
                            && currents.snapshot().iter().all(|current| **current)
                    }
                },
            );
            let outer = parent
                .witnesses
                .clone()
                .unwrap_or_else(|| Live::fixed(Witnesses::new()));
            let witnesses = meet::gated(
                vec![
                    Input::from(&rows),
                    Input::from(&current),
                    Input::from(&currents),
                    Input::from(&outer),
                ],
                {
                    let currents = currents.clone();
                    let rows = rows.clone();
                    move || 1 + currents.snapshot().len().max(rows.snapshot().len())
                },
                {
                    let current = current.clone();
                    move || *current.snapshot()
                },
                move || {
                    let parent_witnesses = outer.snapshot();
                    let mut witnesses = Witnesses::new();
                    for row in rows.snapshot().iter() {
                        let entry = witnesses.entry(row.1.clone()).or_default();
                        if let Some(parent_events) = parent_witnesses.get(&row.0) {
                            entry.extend(parent_events.iter().map(|(id, at)| (*id, *at)));
                        }
                        entry.extend(row.2.iter().map(|(id, at)| (*id, *at)));
                    }
                    witnesses
                },
            )
            .keep_alive(runtime);
            let values = witnesses.map(|witnesses| witnesses.keys().cloned().collect());
            Started {
                piece: super::compose::composed(values, current, Some(witnesses), parent.bindings),
                subscriptions: Vec::new(),
                child: child_space,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_test_support::TestAccount;
    use std::time::Duration;

    type ObservedRows = Vec<(String, Seen)>;

    struct ReadOnWake {
        live: Live<ObservedRows>,
        seen: Arc<Mutex<Vec<ObservedRows>>>,
    }
    impl std::task::Wake for ReadOnWake {
        fn wake(self: Arc<Self>) {
            self.wake_by_ref();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.seen
                .lock()
                .unwrap()
                .push((*self.live.snapshot()).clone());
        }
    }

    #[tokio::test]
    async fn reentrant_event_frames_keep_projection_semijoin_and_intersection_facts_with_membership()
     {
        use std::future::Future;
        use std::task::{Context, Poll, Waker};
        let author = TestAccount::new("projection-reentrant");
        for operation in ["projection", "semijoin", "intersection", "union"] {
            let source = fava_observations::mapped(|event| [event.content.clone()]);
            let old = Arc::new(author.note("x", 1).await);
            (source.on_change)(crate::ObservationChange {
                added_or_updated: [Arc::clone(&old)].into_iter().collect(),
                removed: Default::default(),
            });
            let query = mapped_query(&source);
            let query = match operation {
                "semijoin" => query.intersect_by("allowed".to_owned(), |_| "allowed".to_owned()),
                "intersection" => query.intersect(["x".to_owned(), "y".to_owned()]),
                "union" => query.union(LiveQuery::empty()),
                _ => query,
            };
            let started = query
                .flat_map(|_| ["row".to_owned()])
                .sorted(By::Newest)
                .start();
            assert_eq!(started.live().snapshot().len(), 1);
            let reads = Arc::new(Mutex::new(Vec::new()));
            let waker = Waker::from(Arc::new(ReadOnWake {
                live: started.live(),
                seen: Arc::clone(&reads),
            }));
            let mut context = Context::from_waker(&waker);
            let mut live = started.live();
            let mut changed = Box::pin(live.changed());
            assert_eq!(changed.as_mut().poll(&mut context), Poll::Pending);
            (source.on_change)(crate::ObservationChange {
                added_or_updated: [Arc::new(author.note("y", 2).await)].into_iter().collect(),
                removed: [old.id].into_iter().collect(),
            });
            let reads = reads.lock().unwrap();
            assert!(!reads.is_empty());
            assert!(
                reads
                    .iter()
                    .all(|rows| rows.len() == 1 && rows[0].1.events == 1),
                "{operation}: one selected event names row throughout replacement: {reads:?}"
            );
            assert_eq!(
                started.live().snapshot()[0].1.newest,
                Timestamp::from_secs(2)
            );
        }
    }

    fn mapped_query<V: Ord + Clone + Send + Sync + 'static>(
        mapped: &fava_observations::Mapped<V>,
    ) -> LiveQuery<V> {
        let (values, seen, witnesses) = (
            mapped.values.clone(),
            mapped.seen.clone(),
            mapped.witnesses.clone(),
        );
        LiveQuery::new(Config::default(), move |_, _, _| Started {
            piece: Piece {
                values: values.clone(),
                current: Live::fixed(true),
                seen: Some(seen.clone()),
                witnesses: Some(witnesses.clone()),
                query: None,
                bindings: Arc::new(Bindings::default()),
            },
            subscriptions: Vec::new(),
            child: None,
        })
    }

    #[tokio::test]
    async fn child_value_and_witness_changes_project_synchronously_without_waiting_for_topology_reconciliation()
     {
        let author = TestAccount::new("bound-child-facts");
        let parent = fava_observations::mapped(|event| [event.pubkey]);
        let child = fava_observations::mapped(|event| [event.content.clone()]);
        (parent.on_change)(crate::ObservationChange {
            added_or_updated: [Arc::new(author.note("parent", 1).await)]
                .into_iter()
                .collect(),
            removed: Default::default(),
        });
        let child_query = mapped_query(&child);
        let query = mapped_query(&parent).bind_first(
            move |_| child_query.clone().sorted(By::Newest),
            |person, value| (*person, value.cloned()),
        );
        let started = query.clone().start();
        let piece = started.nested.started(&query);
        assert!(*piece.current.snapshot());
        assert_eq!(
            *started.live().snapshot(),
            BTreeSet::from([(author.public_key(), None)])
        );

        for (at, content) in [(200, "first"), (300, "newest"), (400, "newest")] {
            (child.on_change)(crate::ObservationChange {
                added_or_updated: [Arc::new(author.note(content, at).await)]
                    .into_iter()
                    .collect(),
                removed: Default::default(),
            });
            // No yield or background reconciliation between publishing child facts and reads.
            assert!(*piece.current.snapshot());
            let row = (author.public_key(), Some(content.to_owned()));
            assert_eq!(*started.live().snapshot(), BTreeSet::from([row.clone()]));
            let seen = piece.seen.as_ref().unwrap().snapshot();
            assert_eq!(seen[&row].newest, Timestamp::from_secs(at));
            assert_eq!(seen[&row].events, if at == 400 { 3 } else { 2 });
        }
    }

    #[tokio::test]
    async fn startup_observes_a_parent_change_during_child_construction_and_marks_unreconciled_rows_stale()
     {
        let keys = Value::new(BTreeSet::from([1_u8]));
        let input = keys.live();
        let parent = LiveQuery::new(Config::default(), move |_, _, _| Started {
            piece: Piece::plain(input.clone()),
            subscriptions: Vec::new(),
            child: None,
        });
        let changed = Arc::new(AtomicBool::new(false));
        let query = parent.bind_first(
            {
                let keys = keys.clone();
                move |key| {
                    if *key == 1 && !changed.swap(true, Ordering::SeqCst) {
                        keys.set(BTreeSet::from([2])).unwrap();
                    }
                    LiveQuery::<String>::empty().sorted(By::Newest)
                }
            },
            |key, value| (*key, value.cloned()),
        );
        let started = query.clone().start();
        let mut live = started.live();
        tokio::time::timeout(Duration::from_secs(2), async {
            while *live.snapshot() != BTreeSet::from([(2, None)]) {
                live.changed().await.unwrap();
            }
        })
        .await
        .expect("the change during first-child startup was not lost");
        let piece = started.nested.started(&query);
        assert!(*piece.current.snapshot());

        // This task has not yielded after the source change. Its old child set cannot be
        // called current merely because every old child is current.
        keys.set(BTreeSet::from([3])).unwrap();
        assert!(!*piece.current.snapshot());
        tokio::time::timeout(Duration::from_secs(2), async {
            while *live.snapshot() != BTreeSet::from([(3, None)]) {
                live.changed().await.unwrap();
            }
        })
        .await
        .expect("the next parent selection was reconciled");
        assert!(*piece.current.snapshot());
    }
}
