//! Private lifecycle of this router's accepted-only lookup requests.
use fava_live::{Live, Value};
use fava_routing::RouterOutput;
use fava_subscriptions::{SupportingState, SupportingSubscription};
use nostr::prelude::Event;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use tokio_util::task::TaskTracker;

type Calculate = dyn Fn(&[SupportingState<Event>]) -> RouterOutput + Send + Sync;
pub(super) struct Runtime {
    gate: Mutex<Option<Vec<Weak<Lookup>>>>,
    tasks: TaskTracker,
}
impl Runtime {
    pub(super) fn new() -> Self {
        Self {
            gate: Mutex::new(Some(Vec::new())),
            tasks: TaskTracker::new(),
        }
    }
    pub(super) fn reserve(&self) -> Option<tokio_util::task::task_tracker::TaskTrackerToken> {
        self.gate
            .lock()
            .expect("router admission poisoned")
            .as_ref()
            .map(|_| self.tasks.token())
    }
    pub(super) fn request(
        &self,
        supports: Vec<SupportingSubscription<Event>>,
        calculate: impl Fn(&[SupportingState<Event>]) -> RouterOutput + Send + Sync + 'static,
    ) -> Live<RouterOutput> {
        let cursors: Vec<_> = supports
            .iter()
            .map(SupportingSubscription::changes)
            .collect();
        let lookup = Arc::new(Lookup {
            state: Mutex::new(LookupState {
                supports: Some(Arc::new(supports)),
                epoch: 0,
            }),
            tasks: Mutex::new(Vec::new()),
            value: Value::new(RouterOutput::new([], fava_routing::InitialCheck::Checking)),
            calculate: Box::new(calculate),
        });
        let admitted = {
            let mut gate = self.gate.lock().expect("router admission poisoned");
            if let Some(requests) = gate.as_mut() {
                requests.retain(|request| request.strong_count() != 0);
                requests.push(Arc::downgrade(&lookup));
                true
            } else {
                false
            }
        };
        let live = lookup.value.live().retain_registration(Arc::clone(&lookup));
        if !admitted {
            lookup.close();
            return live;
        }
        lookup.refresh();
        for mut changes in cursors {
            let weak = Arc::downgrade(&lookup);
            let future = async move {
                loop {
                    let changed = changes.changed().await;
                    let Some(lookup) = weak.upgrade() else {
                        return;
                    };
                    lookup.refresh();
                    if changed.is_err() {
                        return;
                    }
                }
            };
            let tracked = {
                let gate = self.gate.lock().expect("router admission poisoned");
                gate.as_ref().map(|_| self.tasks.track_future(future))
            };
            let Some(tracked) = tracked else {
                lookup.close();
                return live;
            };
            let task = tokio::spawn(tracked).abort_handle();
            let mut tasks = lookup.tasks.lock().expect("router request tasks poisoned");
            if lookup.value.is_closed() {
                drop(tasks);
                task.abort();
            } else {
                tasks.push(task);
            }
        }
        live
    }
    pub(super) fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        let requests = {
            self.gate
                .lock()
                .expect("router admission poisoned")
                .take()
                .unwrap_or_default()
        };
        self.tasks.close();
        for request in requests.into_iter().filter_map(|request| request.upgrade()) {
            request.close();
        }
        let tasks = self.tasks.clone();
        Box::pin(async move {
            tasks.wait().await;
        })
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        drop(self.shutdown());
    }
}
struct Lookup {
    state: Mutex<LookupState>,
    tasks: Mutex<Vec<tokio::task::AbortHandle>>,
    value: Value<RouterOutput>,
    calculate: Box<Calculate>,
}
struct LookupState {
    supports: Option<Arc<Vec<SupportingSubscription<Event>>>>,
    epoch: u64,
}
impl Lookup {
    fn refresh(&self) {
        let (supports, epoch) = {
            let mut state = self.state.lock().expect("router request poisoned");
            state.epoch += 1;
            (state.supports.clone(), state.epoch)
        };
        let Some(supports) = supports else {
            return;
        };
        let states: Vec<_> = supports
            .iter()
            .map(SupportingSubscription::snapshot)
            .collect();
        let mut next = (self.calculate)(&states);
        let notification = {
            let state = self.state.lock().expect("router request poisoned");
            if state.supports.is_none() || state.epoch != epoch {
                return;
            }
            let previous = self.value.snapshot();
            next.candidates.extend(previous.candidates.iter().cloned());
            if next == *previous {
                None
            } else {
                self.value.replace(next).ok()
            }
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }
    fn close(&self) {
        let supports = {
            self.state
                .lock()
                .expect("router request poisoned")
                .supports
                .take()
        };
        let tasks =
            { std::mem::take(&mut *self.tasks.lock().expect("router request tasks poisoned")) };
        for task in tasks {
            task.abort();
        }
        drop(supports);
        self.value.close();
    }
}
impl Drop for Lookup {
    fn drop(&mut self) {
        self.close();
    }
}
