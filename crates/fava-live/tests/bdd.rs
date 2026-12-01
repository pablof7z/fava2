use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_live::{Changes, Closed, Input, Live, Value};

const WAIT_TIMEOUT: Duration = Duration::from_secs(1);

struct TrackedResource(Arc<AtomicBool>);

impl Drop for TrackedResource {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[derive(Default, World)]
struct W {
    text_values: BTreeMap<String, Value<String>>,
    text_views: BTreeMap<String, Live<String>>,
    text_snapshots: BTreeMap<String, Arc<String>>,
    cursors: BTreeMap<String, Changes>,

    number_values: BTreeMap<String, Value<u64>>,
    number_views: BTreeMap<String, Live<u64>>,
    compute_counts: BTreeMap<String, Arc<AtomicUsize>>,
    last_number: Option<u64>,

    set_views: BTreeMap<String, Live<BTreeSet<String>>>,

    list_values: BTreeMap<String, Value<Vec<Live<u64>>>>,
    collected_views: BTreeMap<String, Live<Vec<Arc<u64>>>>,

    released_flags: BTreeMap<String, Arc<AtomicBool>>,
}

impl fmt::Debug for W {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("W")
            .field("text_values", &self.text_values.keys().collect::<Vec<_>>())
            .field("text_views", &self.text_views.keys().collect::<Vec<_>>())
            .field("cursors", &self.cursors.keys().collect::<Vec<_>>())
            .field(
                "number_values",
                &self.number_values.keys().collect::<Vec<_>>(),
            )
            .field(
                "number_views",
                &self.number_views.keys().collect::<Vec<_>>(),
            )
            .field("set_views", &self.set_views.keys().collect::<Vec<_>>())
            .field(
                "collected_views",
                &self.collected_views.keys().collect::<Vec<_>>(),
            )
            .field("last_number", &self.last_number)
            .finish()
    }
}

fn single_column_rows(step: &Step) -> Vec<String> {
    step.table
        .as_ref()
        .expect("step requires a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("expected one cell per row");
            };
            cell.clone()
        })
        .collect()
}

fn follows_of(account: &str) -> BTreeSet<String> {
    BTreeSet::from([format!("{account}-friend"), "carol".to_owned()])
}

fn mutes_of(_account: &str) -> BTreeSet<String> {
    BTreeSet::from(["carol".to_owned()])
}

#[given(expr = "a live text value {string} initialized with {string}")]
fn given_text_value(w: &mut W, name: String, initial: String) {
    w.text_values.insert(name, Value::new(initial));
}

#[given(expr = "a live view {string} attached to {string}")]
fn given_text_view(w: &mut W, view_name: String, value_name: String) {
    let value = w
        .text_values
        .get(&value_name)
        .unwrap_or_else(|| panic!("unknown live text value {value_name}"));
    w.text_views.insert(view_name, value.live());
}

#[given(expr = "a fixed live text view {string} with value {string}")]
fn given_fixed_text_view(w: &mut W, view_name: String, value: String) {
    w.text_views.insert(view_name, Live::from(value));
}

#[given(expr = "a change cursor {string} armed on view {string}")]
fn given_cursor(w: &mut W, cursor_name: String, view_name: String) {
    let view = w
        .text_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown text view {view_name}"));
    w.cursors.insert(cursor_name, view.changes());
}

#[given(expr = "a live view {string} is cloned from view {string}")]
#[when(expr = "a live view {string} is cloned from view {string}")]
fn clone_text_view(w: &mut W, clone_name: String, source_name: String) {
    let source = w
        .text_views
        .get(&source_name)
        .unwrap_or_else(|| panic!("unknown text view {source_name}"));
    w.text_views.insert(clone_name, source.clone());
}

#[when(expr = "{string} retains its current snapshot as {string}")]
fn retain_text_snapshot(w: &mut W, view_name: String, snapshot_name: String) {
    let view = w
        .text_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown text view {view_name}"));
    w.text_snapshots.insert(snapshot_name, view.snapshot());
}

#[when(expr = "the live text value {string} is updated to {string}")]
fn update_text_value(w: &mut W, name: String, next: String) {
    let value = w
        .text_values
        .get(&name)
        .unwrap_or_else(|| panic!("unknown live text value {name}"));
    value.set(next).expect("open text producer accepts set");
}

#[when(expr = "the live text value {string} producer is dropped")]
fn drop_text_value(w: &mut W, name: String) {
    w.text_values
        .remove(&name)
        .unwrap_or_else(|| panic!("unknown live text value {name}"));
}

#[when(expr = "the live text value {string} producer is closed")]
fn close_text_value(w: &mut W, name: String) {
    let value = w
        .text_values
        .get(&name)
        .unwrap_or_else(|| panic!("unknown live text value {name}"));
    value.close();
}

#[then(expr = "the retained snapshot {string} still reads {string}")]
fn assert_retained_snapshot(w: &mut W, snapshot_name: String, expected: String) {
    let snapshot = w
        .text_snapshots
        .get(&snapshot_name)
        .unwrap_or_else(|| panic!("unknown snapshot {snapshot_name}"));
    assert_eq!(snapshot.as_str(), expected);
}

#[then(expr = "the live text value {string} snapshot reads {string}")]
fn assert_text_value_snapshot(w: &mut W, name: String, expected: String) {
    let value = w
        .text_values
        .get(&name)
        .unwrap_or_else(|| panic!("unknown live text value {name}"));
    assert_eq!(value.snapshot().as_str(), expected);
}

#[then(expr = "the view {string} snapshot reads {string}")]
fn assert_text_view_snapshot(w: &mut W, view_name: String, expected: String) {
    let view = w
        .text_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown text view {view_name}"));
    assert_eq!(view.snapshot().as_str(), expected);
}

#[then(expr = "the view {string} reports closed")]
fn assert_text_view_closed(w: &mut W, view_name: String) {
    let view = w
        .text_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown text view {view_name}"));
    assert!(view.is_closed());
}

#[when(expr = "awaiting a change on view {string} wakes once")]
#[then(expr = "awaiting a change on view {string} wakes once")]
async fn await_text_view_wakes(w: &mut W, view_name: String) {
    let view = w
        .text_views
        .get_mut(&view_name)
        .unwrap_or_else(|| panic!("unknown text view {view_name}"));
    let result = tokio::time::timeout(WAIT_TIMEOUT, view.changed())
        .await
        .expect("view wake timed out");
    assert_eq!(result, Ok(()));
}

#[then(expr = "awaiting a change on view {string} reports closed")]
async fn await_text_view_closed(w: &mut W, view_name: String) {
    let view = w
        .text_views
        .get_mut(&view_name)
        .unwrap_or_else(|| panic!("unknown text view {view_name}"));
    let result = tokio::time::timeout(WAIT_TIMEOUT, view.changed())
        .await
        .expect("closed view wait timed out");
    assert_eq!(result, Err(Closed));
}

#[then(expr = "view {string} has no pending wake")]
async fn assert_text_view_no_pending_wake(w: &mut W, view_name: String) {
    let view = w
        .text_views
        .get_mut(&view_name)
        .unwrap_or_else(|| panic!("unknown text view {view_name}"));
    tokio::select! {
        biased;
        result = view.changed() => panic!("expected no pending wake on view {view_name}, got {result:?}"),
        () = std::future::ready(()) => {}
    }
}

#[then(expr = "awaiting a change on cursor {string} wakes once")]
async fn await_cursor_wakes(w: &mut W, cursor_name: String) {
    let cursor = w
        .cursors
        .get_mut(&cursor_name)
        .unwrap_or_else(|| panic!("unknown cursor {cursor_name}"));
    let result = tokio::time::timeout(WAIT_TIMEOUT, cursor.changed())
        .await
        .expect("cursor wake timed out");
    assert_eq!(result, Ok(()));
}

#[then(expr = "cursor {string} has no pending wake")]
async fn assert_cursor_no_pending_wake(w: &mut W, cursor_name: String) {
    let cursor = w
        .cursors
        .get_mut(&cursor_name)
        .unwrap_or_else(|| panic!("unknown cursor {cursor_name}"));
    tokio::select! {
        biased;
        result = cursor.changed() => panic!("expected no pending wake on cursor {cursor_name}, got {result:?}"),
        () = std::future::ready(()) => {}
    }
}

#[given(expr = "a live number {string} initialized with {int}")]
fn given_number_value(w: &mut W, name: String, initial: u64) {
    w.number_values.insert(name, Value::new(initial));
}

#[given(expr = "a counted doubled view {string} mapped from {string}")]
fn given_counted_doubled_view(w: &mut W, view_name: String, source_name: String) {
    let source = w
        .number_values
        .get(&source_name)
        .unwrap_or_else(|| panic!("unknown live number {source_name}"));
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    let doubled = source.live().map(move |value| {
        counted.fetch_add(1, Ordering::SeqCst);
        value * 2
    });
    w.compute_counts.insert(view_name.clone(), runs);
    w.number_views.insert(view_name, doubled);
}

#[when(expr = "the live number {string} is updated to {int}")]
fn update_number_value(w: &mut W, name: String, next: u64) {
    let value = w
        .number_values
        .get(&name)
        .unwrap_or_else(|| panic!("unknown live number {name}"));
    value.set(next).expect("open number producer accepts set");
}

#[when(expr = "the live number {string} producer is closed")]
fn close_number_value(w: &mut W, name: String) {
    let value = w
        .number_values
        .get(&name)
        .unwrap_or_else(|| panic!("unknown live number {name}"));
    value.close();
}

#[when(expr = "the number view {string} snapshot is read twice")]
fn read_number_snapshot_twice(w: &mut W, view_name: String) {
    let view = w
        .number_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown number view {view_name}"));
    let first = *view.snapshot();
    let second = *view.snapshot();
    assert_eq!(first, second);
    w.last_number = Some(second);
}

#[then(expr = "the last number snapshot reads {int}")]
fn assert_last_number_snapshot(w: &mut W, expected: u64) {
    assert_eq!(w.last_number, Some(expected));
}

#[then(expr = "the computation count for {string} is {int}")]
fn assert_compute_count(w: &mut W, view_name: String, expected: usize) {
    let count = w
        .compute_counts
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown compute counter {view_name}"));
    assert_eq!(count.load(Ordering::SeqCst), expected);
}

#[then(expr = "the number view {string} snapshot reads {int}")]
fn assert_number_view_snapshot(w: &mut W, view_name: String, expected: u64) {
    let view = w
        .number_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown number view {view_name}"));
    assert_eq!(*view.snapshot(), expected);
}

#[then(expr = "awaiting a change on number view {string} wakes once")]
async fn await_number_view_wakes(w: &mut W, view_name: String) {
    let view = w
        .number_views
        .get_mut(&view_name)
        .unwrap_or_else(|| panic!("unknown number view {view_name}"));
    let result = tokio::time::timeout(WAIT_TIMEOUT, view.changed())
        .await
        .expect("number view wake timed out");
    assert_eq!(result, Ok(()));
}

#[then(expr = "awaiting a change on number view {string} reports closed")]
async fn await_number_view_closed(w: &mut W, view_name: String) {
    let view = w
        .number_views
        .get_mut(&view_name)
        .unwrap_or_else(|| panic!("unknown number view {view_name}"));
    let result = tokio::time::timeout(WAIT_TIMEOUT, view.changed())
        .await
        .expect("closed number view wait timed out");
    assert_eq!(result, Err(Closed));
}

#[then(expr = "the number view {string} reports open")]
fn assert_number_view_open(w: &mut W, view_name: String) {
    let view = w
        .number_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown number view {view_name}"));
    assert!(!view.is_closed());
}

#[then(expr = "the number view {string} reports closed")]
fn assert_number_view_closed(w: &mut W, view_name: String) {
    let view = w
        .number_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown number view {view_name}"));
    assert!(view.is_closed());
}

#[given(expr = "a follows-minus-mutes view {string} derived from {string} via zip and map")]
fn given_follows_minus_mutes(w: &mut W, view_name: String, account_name: String) {
    let account = w
        .text_values
        .get(&account_name)
        .unwrap_or_else(|| panic!("unknown live text value {account_name}"));
    let follows = account.live().map(|account| follows_of(account));
    let mutes = account.live().map(|account| mutes_of(account));
    let visible = follows.zip(&mutes).map(|(follows, mutes)| {
        follows
            .difference(mutes)
            .cloned()
            .collect::<BTreeSet<String>>()
    });
    w.set_views.insert(view_name, visible);
}

#[then(expr = "the set view {string} snapshot contains only")]
fn assert_set_view_snapshot(w: &mut W, view_name: String, step: &Step) {
    let view = w
        .set_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown set view {view_name}"));
    let expected: BTreeSet<String> = single_column_rows(step).into_iter().collect();
    assert_eq!(*view.snapshot(), expected);
}

#[then(expr = "awaiting a change on set view {string} wakes once")]
async fn await_set_view_wakes(w: &mut W, view_name: String) {
    let view = w
        .set_views
        .get_mut(&view_name)
        .unwrap_or_else(|| panic!("unknown set view {view_name}"));
    let result = tokio::time::timeout(WAIT_TIMEOUT, view.changed())
        .await
        .expect("set view wake timed out");
    assert_eq!(result, Ok(()));
}

#[given(expr = r"a collected all\(\) view {string} watching live numbers")]
fn given_collected_view(w: &mut W, view_name: String, step: &Step) {
    let views: Vec<Live<u64>> = single_column_rows(step)
        .into_iter()
        .map(|name| {
            w.number_values
                .get(&name)
                .unwrap_or_else(|| panic!("unknown live number {name}"))
                .live()
        })
        .collect();
    let list = Value::new(views);
    let collected = list.live().all();
    w.list_values.insert(view_name.clone(), list);
    w.collected_views.insert(view_name, collected);
}

#[when(expr = "the list behind {string} changes to live numbers")]
fn update_collected_list(w: &mut W, view_name: String, step: &Step) {
    let views: Vec<Live<u64>> = single_column_rows(step)
        .into_iter()
        .map(|name| {
            w.number_values
                .get(&name)
                .unwrap_or_else(|| panic!("unknown live number {name}"))
                .live()
        })
        .collect();
    let list = w
        .list_values
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown list for {view_name}"));
    list.set(views).expect("open list accepts set");
}

#[then(expr = "the collected view {string} snapshot reads")]
fn assert_collected_snapshot(w: &mut W, view_name: String, step: &Step) {
    let view = w
        .collected_views
        .get(&view_name)
        .unwrap_or_else(|| panic!("unknown collected view {view_name}"));
    let expected: Vec<u64> = single_column_rows(step)
        .into_iter()
        .map(|cell| cell.parse().expect("expected u64 cell"))
        .collect();
    let actual: Vec<u64> = view.snapshot().iter().map(|value| **value).collect();
    assert_eq!(actual, expected);
}

#[then(expr = "awaiting a change on collected view {string} wakes once")]
async fn await_collected_view_wakes(w: &mut W, view_name: String) {
    let view = w
        .collected_views
        .get_mut(&view_name)
        .unwrap_or_else(|| panic!("unknown collected view {view_name}"));
    let result = tokio::time::timeout(WAIT_TIMEOUT, view.changed())
        .await
        .expect("collected view wake timed out");
    assert_eq!(result, Ok(()));
}

#[given(expr = "a derived sum view {string} built with Live::derived from {string} and {string}")]
fn given_derived_sum_view(w: &mut W, view_name: String, left_name: String, right_name: String) {
    let left_live = w
        .number_values
        .get(&left_name)
        .unwrap_or_else(|| panic!("unknown live number {left_name}"))
        .live();
    let right_live = w
        .number_values
        .get(&right_name)
        .unwrap_or_else(|| panic!("unknown live number {right_name}"))
        .live();
    let sum = Live::derived([Input::from(&left_live), Input::from(&right_live)], {
        let (left_live, right_live) = (left_live.clone(), right_live.clone());
        move || *left_live.snapshot() + *right_live.snapshot()
    });
    w.number_views.insert(view_name, sum);
}

#[given(expr = "a {int}-layer shared diamond view {string} derived from {string}")]
fn given_diamond_view(w: &mut W, layers: usize, view_name: String, seed_name: String) {
    let mut current = w
        .number_values
        .get(&seed_name)
        .unwrap_or_else(|| panic!("unknown live number {seed_name}"))
        .live();
    for _ in 0..layers {
        current = current.zip(&current).map(|(left, right)| **left + **right);
    }
    w.number_views.insert(view_name, current);
}

#[given(
    expr = "a derived input view {string} mapped from {string} retaining resource {string} via keep_alive"
)]
fn given_derived_input_with_keep_alive(
    w: &mut W,
    view_name: String,
    source_name: String,
    resource_name: String,
) {
    let source = w
        .number_values
        .get(&source_name)
        .unwrap_or_else(|| panic!("unknown live number {source_name}"));
    let released = Arc::new(AtomicBool::new(false));
    let view = source
        .live()
        .map(|value| *value)
        .keep_alive(Arc::new(TrackedResource(Arc::clone(&released))));
    w.released_flags.insert(resource_name, released);
    w.number_views.insert(view_name, view);
}

#[given(expr = "a downstream view {string} mapped from number view {string}")]
fn given_downstream_number_view(w: &mut W, view_name: String, upstream_name: String) {
    let upstream = w
        .number_views
        .get(&upstream_name)
        .unwrap_or_else(|| panic!("unknown number view {upstream_name}"));
    w.number_views
        .insert(view_name, upstream.map(|value| value + 1));
}

#[when(expr = "the number view {string} is dropped")]
fn drop_number_view(w: &mut W, view_name: String) {
    w.number_views
        .remove(&view_name)
        .unwrap_or_else(|| panic!("unknown number view {view_name}"));
}

#[given(
    expr = "a source view {string} attached to {string} retaining resource {string} via keep_alive"
)]
fn given_source_view_with_keep_alive(
    w: &mut W,
    view_name: String,
    value_name: String,
    resource_name: String,
) {
    let value = w
        .text_values
        .get(&value_name)
        .unwrap_or_else(|| panic!("unknown live text value {value_name}"));
    let released = Arc::new(AtomicBool::new(false));
    let view = value
        .live()
        .keep_alive(Arc::new(TrackedResource(Arc::clone(&released))));
    w.released_flags.insert(resource_name, released);
    w.text_views.insert(view_name, view);
}

#[then(expr = "the tracked resource {string} is still alive")]
fn assert_resource_alive(w: &mut W, resource_name: String) {
    let released = w
        .released_flags
        .get(&resource_name)
        .unwrap_or_else(|| panic!("unknown resource {resource_name}"));
    assert!(!released.load(Ordering::SeqCst));
}

#[then(expr = "the tracked resource {string} is released")]
fn assert_resource_released(w: &mut W, resource_name: String) {
    let released = w
        .released_flags
        .get(&resource_name)
        .unwrap_or_else(|| panic!("unknown resource {resource_name}"));
    assert!(released.load(Ordering::SeqCst));
}

#[given(expr = "a zipped sum view {string} from {string} and {string}")]
fn given_zipped_sum_view(w: &mut W, view_name: String, left_name: String, right_name: String) {
    let left = w
        .number_values
        .get(&left_name)
        .unwrap_or_else(|| panic!("unknown live number {left_name}"))
        .live();
    let right = w
        .number_values
        .get(&right_name)
        .unwrap_or_else(|| panic!("unknown live number {right_name}"))
        .live();
    let combined = left.zip(&right).map(|(l, r)| **l + **r);
    w.number_views.insert(view_name, combined);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
