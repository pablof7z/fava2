use super::*;
use fava_observations::Witnesses;
use fava_primitives::{EventId, Timestamp};

type Events = BTreeMap<EventId, Timestamp>;
type Row<O> = (O, Events);
type ChildFactory<V, W> = dyn Fn(&V) -> SortedQuery<W> + Send + Sync;
type Project<V, W, O> = dyn Fn(&V, Option<&W>) -> O + Send + Sync;

struct Child<W, O> {
    space: Arc<NestedQueries>,
    _query: SortedQuery<W>,
    row: Live<Row<O>>,
    current: Live<bool>,
}

struct Enrichment<V, W, O> {
    parent: Piece<V>,
    space: Weak<NestedQueries>,
    config: Config,
    factory: Arc<ChildFactory<V, W>>,
    project: Arc<Project<V, W, O>>,
    children: Mutex<BTreeMap<V, Child<W, O>>>,
    rows: Value<Vec<Live<Row<O>>>>,
    currents: Value<Vec<Live<bool>>>,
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
            let seen = piece
                .seen
                .clone()
                .unwrap_or_else(|| Live::fixed(BTreeMap::new()));
            let witnesses = piece
                .witnesses
                .unwrap_or_else(|| Live::fixed(Witnesses::new()));
            let outer = self
                .parent
                .witnesses
                .clone()
                .unwrap_or_else(|| Live::fixed(Witnesses::new()));
            let row = Live::derived(
                [
                    Input::from(&seen),
                    Input::from(&witnesses),
                    Input::from(&outer),
                ],
                {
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
                        let mut events = outer.snapshot().get(&value).cloned().unwrap_or_default();
                        if let Some(first) = first
                            && let Some(child_events) = witnesses.snapshot().get(&first)
                        {
                            events.extend(child_events.iter().map(|(id, at)| (*id, *at)));
                        }
                        (output, events)
                    }
                },
            );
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
            let _ = self
                .rows
                .set(children.values().map(|child| child.row.clone()).collect());
            let _ = self.currents.set(
                children
                    .values()
                    .map(|child| child.current.clone())
                    .collect(),
            );
        }
        *self.children.lock().expect("bound children poisoned") = children;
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
            let parent = space.started(&self);
            let runtime = Arc::new(Enrichment {
                parent: parent.clone(),
                space: Arc::downgrade(space),
                config: effective.clone(),
                factory: factory.clone(),
                project: project.clone(),
                children: Mutex::new(BTreeMap::new()),
                rows: Value::new(Vec::new()),
                currents: Value::new(Vec::new()),
                task: Mutex::new(None),
                stopped: AtomicBool::new(false),
            });
            let control: Arc<dyn Stop> = runtime.clone();
            {
                let mut controls = space.controls.lock().expect("query controls poisoned");
                controls.retain(|control| control.strong_count() > 0);
                controls.push(Arc::downgrade(&control));
            }
            runtime.reconcile();
            let input = Live::derived(
                [Input::from(&parent.values), Input::from(&parent.current)],
                || (),
            );
            let mut changes = input.changes();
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
            let current = Live::derived([Input::from(&parent.current), Input::from(&currents)], {
                let parent_current = parent.current.clone();
                let currents = currents.clone();
                move || {
                    *parent_current.snapshot()
                        && currents.snapshot().iter().all(|current| **current)
                }
            });
            let witnesses = meet::gated(
                vec![Input::from(&rows), Input::from(&current)],
                {
                    let currents = currents.clone();
                    move || 1 + currents.snapshot().len()
                },
                {
                    let current = current.clone();
                    move || *current.snapshot()
                },
                move || {
                    let mut witnesses = Witnesses::new();
                    for row in rows.snapshot().iter() {
                        witnesses
                            .entry(row.0.clone())
                            .or_default()
                            .extend(row.1.iter().map(|(id, at)| (*id, *at)));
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
