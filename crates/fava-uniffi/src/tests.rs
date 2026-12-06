use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava_live::Value;
use tokio::sync::Notify;

use crate::{LiveListener, PrivateKeyBytes, UniFfiTag};

#[derive(Clone, uniffi::Object)]
struct Counter(u64);

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
struct Status {
    label: String,
    ready: bool,
}

live!(LiveCounter, Counter);
live!(LiveMaybeCounter, Option<Counter>);
live!(LiveFlag, copy bool);
live!(LiveStatus, clone Status);

#[crate::export]
fn spawn_and_wait() -> u64 {
    let (sender, receiver) = std::sync::mpsc::channel();
    tokio::spawn(async move { sender.send(7).unwrap() });
    receiver.recv().unwrap()
}

#[crate::export]
async fn sleep_then_spawn() -> u64 {
    tokio::time::sleep(Duration::from_millis(5)).await;
    tokio::spawn(async { 9 }).await.unwrap()
}

#[crate::export]
impl Counter {
    fn spawn_and_wait(&self) -> u64 {
        let (sender, receiver) = std::sync::mpsc::channel();
        let value = self.0;
        tokio::spawn(async move { sender.send(value + 7).unwrap() });
        receiver.recv().unwrap()
    }
}

/// Counts wakes, and holds each one for `busy`.
struct Wakes {
    count: AtomicUsize,
    woken: Notify,
    busy: Duration,
}

impl Wakes {
    fn new(busy: Duration) -> Arc<Self> {
        Arc::new(Self {
            count: AtomicUsize::new(0),
            woken: Notify::new(),
            busy,
        })
    }
}

#[async_trait::async_trait]
impl LiveListener for Wakes {
    async fn changed(&self) {
        self.count.fetch_add(1, Ordering::SeqCst);
        self.woken.notify_one();
        tokio::time::sleep(self.busy).await;
    }
}

#[test]
fn exported_functions_run_with_the_runtime_entered() {
    // A plain thread has no Tokio context of its own.
    assert_eq!(spawn_and_wait(), 7);
    assert_eq!(Counter(1).spawn_and_wait(), 8);
}

#[tokio::test]
async fn exported_async_functions_are_polled_with_the_runtime_entered() {
    // The test's own runtime polls this; the call spawns onto the projection's.
    assert_eq!(sleep_then_spawn().await, 9);
}

#[tokio::test]
async fn a_change_wakes_the_listener_and_the_snapshot_is_the_new_value() {
    let value = Value::new(Counter(1));
    let live = LiveCounter::new(value.live());
    assert_eq!(live.snapshot().0, 1);

    let wakes = Wakes::new(Duration::ZERO);
    let _listening = live.listen(wakes.clone());
    value.set(Counter(2)).unwrap();
    wakes.woken.notified().await;
    assert_eq!(live.snapshot().0, 2);
}

#[tokio::test]
async fn an_optional_live_value_snapshots_as_nothing_then_the_object() {
    let value = Value::new(None);
    let live = LiveMaybeCounter::new(value.live());
    assert!(live.snapshot().is_none());

    let wakes = Wakes::new(Duration::ZERO);
    let _listening = live.listen(wakes.clone());
    value.set(Some(Counter(5))).unwrap();
    wakes.woken.notified().await;
    assert_eq!(live.snapshot().expect("the value arrived").0, 5);

    value.set(None).unwrap();
    wakes.woken.notified().await;
    assert!(live.snapshot().is_none());
}

#[tokio::test]
async fn a_plain_live_value_snapshots_as_the_value_itself() {
    let value = Value::new(false);
    let live = LiveFlag::new(value.live());
    assert!(!live.snapshot());

    let wakes = Wakes::new(Duration::ZERO);
    let _listening = live.listen(wakes.clone());
    value.set(true).unwrap();
    wakes.woken.notified().await;
    assert!(live.snapshot());
}

#[tokio::test]
async fn a_clone_live_value_snapshots_by_value_and_wakes_on_change() {
    let initial = Status {
        label: "pending".into(),
        ready: false,
    };
    let updated = Status {
        label: "active".into(),
        ready: true,
    };
    let value = Value::new(initial.clone());
    let live = LiveStatus::new(value.live());
    assert_eq!(live.snapshot(), initial);

    let wakes = Wakes::new(Duration::ZERO);
    let _listening = live.listen(wakes.clone());
    value.set(updated.clone()).unwrap();
    wakes.woken.notified().await;
    assert_eq!(live.snapshot(), updated);
}

#[tokio::test]
async fn a_change_before_the_tasks_first_poll_is_not_lost() {
    let value = Value::new(Counter(1));
    let live = LiveCounter::new(value.live());
    let wakes = Wakes::new(Duration::ZERO);
    let _listening = live.listen(wakes.clone());
    // `listen` has returned, so its cursor exists; the change lands whether or not the task ran.
    value.set(Counter(2)).unwrap();
    tokio::time::timeout(Duration::from_secs(5), wakes.woken.notified())
        .await
        .expect("the change wakes the listener");
}

#[tokio::test]
async fn changes_during_a_wake_give_one_more_wake() {
    let value = Value::new(Counter(0));
    let live = LiveCounter::new(value.live());
    let wakes = Wakes::new(Duration::from_millis(100));
    let _listening = live.listen(wakes.clone());
    value.set(Counter(1)).unwrap();
    wakes.woken.notified().await;
    for count in 2..=200 {
        value.set(Counter(count)).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(wakes.count.load(Ordering::SeqCst), 2);
    assert_eq!(live.snapshot().0, 200);
}

#[tokio::test]
async fn dropping_the_listening_stops_the_wakes() {
    let value = Value::new(Counter(0));
    let live = LiveCounter::new(value.live());
    let wakes = Wakes::new(Duration::ZERO);
    let listening = live.listen(wakes.clone());
    value.set(Counter(1)).unwrap();
    wakes.woken.notified().await;
    drop(listening);
    tokio::time::sleep(Duration::from_millis(50)).await;
    value.set(Counter(2)).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(wakes.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_closed_value_ends_the_task() {
    let value = Value::new(Counter(0));
    let live = LiveCounter::new(value.live());
    let wakes = Wakes::new(Duration::ZERO);
    let _listening = live.listen(wakes.clone());
    value.close();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(wakes.count.load(Ordering::SeqCst), 0);
}

#[test]
fn a_private_key_crosses_as_exactly_32_bytes() {
    use uniffi::{Lift, Lower};

    let key = <PrivateKeyBytes as Lower<UniFfiTag>>::lower([5; 32]);
    assert_eq!(
        <PrivateKeyBytes as Lift<UniFfiTag>>::try_lift(key).unwrap(),
        [5; 32]
    );

    let short = <Vec<u8> as Lower<UniFfiTag>>::lower(vec![5; 31]);
    assert!(<PrivateKeyBytes as Lift<UniFfiTag>>::try_lift(short).is_err());
}

by_value!(Counter);

#[derive(uniffi::Record)]
struct Pair {
    first: Counter,
    second: Option<Counter>,
}

#[crate::export]
fn swap(pair: Pair) -> Pair {
    Pair {
        first: pair.second.unwrap_or(Counter(0)),
        second: Some(pair.first),
    }
}

#[test]
fn an_object_crosses_by_value_as_a_field_and_as_an_argument() {
    use uniffi::{Lift, Lower};

    let pair = Pair {
        first: Counter(1),
        second: Some(Counter(2)),
    };
    let buffer = <Pair as Lower<UniFfiTag>>::lower_into_rust_buffer(swap(pair));
    let swapped = <Pair as Lift<UniFfiTag>>::try_lift_from_rust_buffer(buffer).unwrap();
    assert_eq!(swapped.first.0, 2);
    assert_eq!(swapped.second.unwrap().0, 1);

    let handle = <Counter as Lower<UniFfiTag>>::lower(Counter(9));
    assert_eq!(<Counter as Lift<UniFfiTag>>::try_lift(handle).unwrap().0, 9);
}

#[tokio::test]
async fn a_listening_runs_its_task_until_it_drops() {
    struct Flag(Arc<AtomicUsize>);
    impl Drop for Flag {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let released = Arc::new(AtomicUsize::new(0));
    let held = Flag(Arc::clone(&released));
    let listening = crate::listening(async move {
        let _held = held;
        std::future::pending::<()>().await;
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(released.load(Ordering::SeqCst), 0);
    drop(listening);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        released.load(Ordering::SeqCst),
        1,
        "aborting releases what the task held"
    );
}
