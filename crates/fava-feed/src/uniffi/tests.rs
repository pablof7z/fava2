//! The projection delivers the feed's own steps and keeps nothing else alive.

use std::sync::Mutex;
use std::time::Duration;

use tokio::sync::Notify;

use super::*;
use crate::tests::{Harness, eventually};

/// Stands in for the app's Swift class: it keeps a copy of the list by applying the positions it
/// is given and sorts, searches and filters nothing.
#[derive(Default)]
struct Copy {
    rows: Mutex<Vec<(EventId, Arc<Event>)>>,
    calls: Mutex<Vec<usize>>,
    called: Notify,
}

impl Copy {
    fn ids(&self) -> Vec<EventId> {
        self.rows.lock().unwrap().iter().map(|row| row.0).collect()
    }
}

#[async_trait::async_trait]
impl FeedListener for Copy {
    async fn changed(&self, steps: Vec<FeedStep>) {
        let mut rows = self.rows.lock().unwrap();
        self.calls.lock().unwrap().push(steps.len());
        for step in &steps {
            for position in &step.removed {
                rows.remove(*position as usize);
            }
            for placed in &step.inserted {
                rows.insert(
                    placed.index as usize,
                    (placed.id, Arc::clone(&placed.event)),
                );
            }
            for placed in &step.updated {
                rows[placed.index as usize] = (placed.id, Arc::clone(&placed.event));
            }
        }
        drop(rows);
        self.called.notify_one();
    }
}

#[tokio::test]
async fn a_listener_applying_the_steps_keeps_a_copy_equal_to_the_list() {
    let harness = Harness::new();
    harness
        .relay("a")
        .store(harness.notes(&[10, 20, 30, 40]).await);
    let feed = Feed::uniffi_new(vec![Arc::new(
        harness.on("a").subscribe(harness.alice_notes().limit(3)),
    )]);
    // Rust composes on the whole list; the projection delivers steps only.
    let events = feed.events();
    let copy = Arc::new(Copy::default());
    let _listening = feed.uniffi_listen(copy.clone());

    for round in 0..4u64 {
        match round {
            0 => {}
            1 => feed.uniffi_load_older(2),
            _ => {
                let arrival = harness.alice.note("arrival", 100 + round).await;
                harness.relay("a").push(arrival).await;
            }
        }
        eventually("the copy equals the list", || {
            let list = events.snapshot();
            let rows = copy.rows.lock().unwrap();
            list.len() == rows.len()
                && list
                    .iter()
                    .zip(rows.iter())
                    .all(|(a, b)| Arc::ptr_eq(a, &b.1))
                && !list.is_empty()
        })
        .await;
    }
    assert_eq!(
        copy.ids(),
        events.snapshot().iter().map(|e| e.id).collect::<Vec<_>>()
    );
    assert!(copy.calls.lock().unwrap().iter().all(|steps| *steps > 0));
}

#[tokio::test]
async fn dropping_the_listening_releases_the_listener_and_the_feed() {
    let harness = Harness::new();
    harness.relay("a").store(harness.notes(&[10, 20]).await);
    let feed = Feed::uniffi_new(vec![Arc::new(
        harness.on("a").subscribe(harness.alice_notes()),
    )]);
    let copy = Arc::new(Copy::default());
    let listening = feed.uniffi_listen(copy.clone());
    tokio::time::timeout(Duration::from_secs(3), copy.called.notified())
        .await
        .expect("the first call holds the list");
    assert_eq!(Arc::strong_count(&copy), 2);

    drop(listening);
    eventually("the task released the listener", || {
        Arc::strong_count(&copy) == 1
    })
    .await;
}
