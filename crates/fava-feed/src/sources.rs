//! The feed's source inputs and its one keyed source registry.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fava::{StartedSubscriptionSet, SubscribeBuilder, SubscriptionSet};
use tokio::sync::watch;

use crate::{Feed, OpenSource, Shared, open};

/// Input conversion for [`Feed::new`]. The discriminator lets ordinary iterators and a lazy
/// native source description share the constructor without restricting either input family.
#[doc(hidden)]
pub trait FeedSources<Kind> {
    fn into_feed(self) -> Feed;
}

impl<I> FeedSources<()> for I
where
    I: IntoIterator<Item = SubscribeBuilder>,
{
    fn into_feed(self) -> Feed {
        Feed::create(|shared, ended| {
            Arc::new(Fixed(
                self.into_iter()
                    .enumerate()
                    .map(|(index, builder)| open(shared, ended, index, builder))
                    .collect(),
            ))
        })
    }
}

impl<K> FeedSources<(K,)> for SubscriptionSet<K>
where
    K: Ord + Clone + Send + Sync + 'static,
{
    fn into_feed(self) -> Feed {
        Feed::create(|shared, ended| Dynamic::open(self, shared, ended))
    }
}

pub(super) trait Sources: Send + Sync {
    fn snapshot(&self) -> Vec<Arc<OpenSource>>;
    fn close(&self);
    fn stop(&self);
}

struct Fixed(Vec<Arc<OpenSource>>);

impl Sources for Fixed {
    fn snapshot(&self) -> Vec<Arc<OpenSource>> {
        self.0.clone()
    }

    fn close(&self) {
        for source in &self.0 {
            source.close();
        }
    }

    fn stop(&self) {
        for source in &self.0 {
            source.stop();
        }
    }
}

struct Dynamic<K>
where
    K: Ord + Clone + Send + Sync + 'static,
{
    input: StartedSubscriptionSet<K>,
    sources: Mutex<BTreeMap<K, Arc<OpenSource>>>,
    next_index: AtomicUsize,
    shared: Arc<Shared>,
    ended: watch::Receiver<()>,
    watching: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl<K> Dynamic<K>
where
    K: Ord + Clone + Send + Sync + 'static,
{
    fn open(
        input: SubscriptionSet<K>,
        shared: &Arc<Shared>,
        ended: &watch::Receiver<()>,
    ) -> Arc<Self> {
        let input = input.start();
        // Register before the initial read, so a change while sources start is still observed.
        let mut keys = input.keys().changes();
        let registry = Arc::new(Self {
            input,
            sources: Mutex::default(),
            next_index: AtomicUsize::new(0),
            shared: Arc::clone(shared),
            ended: ended.clone(),
            watching: Mutex::new(None),
        });
        registry.reconcile();
        let weak = Arc::downgrade(&registry);
        let mut ended = ended.clone();
        let watching = tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = keys.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let Some(registry) = weak.upgrade() else { break; };
                        if registry.shared.is_stopped() { break; }
                        registry.reconcile();
                    }
                    _ = ended.changed() => break,
                }
            }
        });
        *registry
            .watching
            .lock()
            .expect("feed source watcher poisoned") = Some(watching);
        registry
    }

    fn reconcile(&self) {
        if self.shared.is_stopped() {
            return;
        }
        let wanted: BTreeSet<K> = (*self.input.keys().snapshot()).clone();
        let (removed, added) = {
            let mut sources = self.sources.lock().expect("feed sources poisoned");
            let removed: Vec<_> = sources
                .keys()
                .filter(|key| !wanted.contains(*key))
                .cloned()
                .collect();
            let removed: Vec<_> = removed
                .into_iter()
                .filter_map(|key| sources.remove(&key))
                .collect();
            let added: Vec<_> = wanted
                .into_iter()
                .filter(|key| !sources.contains_key(key))
                .collect();
            (removed, added)
        };
        // Native starts, stops and callbacks run outside the registry lock.
        for source in removed {
            source.remove();
        }
        for key in added {
            if self.shared.is_stopped() {
                break;
            }
            let builder = self.input.builder(&key);
            let index = self.next_index.fetch_add(1, Ordering::Relaxed);
            let source = open(&self.shared, &self.ended, index, builder);
            if self.shared.is_stopped() {
                source.stop();
                break;
            }
            if !self.shared.is_open() {
                source.close();
            }
            self.sources
                .lock()
                .expect("feed sources poisoned")
                .insert(key, source);
        }
        self.shared.bump_relays();
    }
}

impl<K> Sources for Dynamic<K>
where
    K: Ord + Clone + Send + Sync + 'static,
{
    fn snapshot(&self) -> Vec<Arc<OpenSource>> {
        let mut sources: Vec<_> = self
            .sources
            .lock()
            .expect("feed sources poisoned")
            .values()
            .cloned()
            .collect();
        sources.sort_by_key(|source| source.index);
        sources
    }

    fn close(&self) {
        self.input.close();
        for source in self.snapshot() {
            source.close();
        }
    }

    fn stop(&self) {
        self.input.stop();
        if let Some(watching) = self
            .watching
            .lock()
            .expect("feed source watcher poisoned")
            .take()
        {
            watching.abort();
        }
        for source in self.snapshot() {
            source.stop();
        }
    }
}

impl<K> Drop for Dynamic<K>
where
    K: Ord + Clone + Send + Sync + 'static,
{
    fn drop(&mut self) {
        self.stop();
    }
}
