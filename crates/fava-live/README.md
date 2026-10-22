# fava-live

Shared observation of values that change while an app holds them, and values derived from other
live values. Every owner of changing state across fava2 (the current account, a subscription's
results, a protocol crate's follow set, a relay's connection state) shows it as a `Live<T>`, so a
reader always reads the same way regardless of which crate produced the value.

## State

- A `Value<T>` is the producer: it holds one current immutable value, a monotonic revision, and
  whether it has closed. `Value` is a cheap `Clone`: clones share the same underlying producer.
- A `Live<T>` is a view: either a *source* view following one `Value` (`Value::live()`), or a
  *derived* view computed from other views (`Live::map`, `Live::zip`, `Live::all`,
  `Live::derived`). `Live` is also `Clone`; a clone gets its own independent wake cursor starting
  at the clone's current value, not the original's history.
- A `Changes` is a type-erased, wake-only cursor. Taking one fresh from a view with
  `Live::changes()` starts it caught up to the view's current value. Cloning an *existing*
  `Changes` you already hold is different: the clone inherits the exact same cursor position,
  including any wake that landed but hasn't been consumed yet.
- A `Capture<T>` is one coherent snapshot: a value, its revision, and whether the producer had
  closed, all read together so they can never disagree with each other. `value_arc()` clones the
  retained `Arc<T>` itself, not the data.
- `Closed` is the error every wait, and `Value::set`, returns once a producer has closed for good.
  `Value::set_notify_later` is different: once closed, it rejects with `Err(value)`, the exact
  input handed back.

## Change signals

A wake means only "this may have changed, read again"; it never carries the new value, and a
derived view wakes whenever any of its inputs wakes even if its own computed result would not
change. `Value::set(value)` installs a value and wakes every attached view immediately. Several
`set` calls that land before a reader gets around to reading again coalesce into one wake. Each
view's `changed()` is a separate cursor: two views (or a view and its clone) each see only
wakes that happen after they were created.

`Value::set_notify_later(value)` installs the value and bumps the revision immediately — a direct
`snapshot()`/`capture()` read already sees it — but returns a `Notification` instead of waking
anyone right away: no wake happens, and the value it replaced isn't dropped, until
`notification.notify()` runs. `Notification` holds its producer only weakly, so a pending one does
not keep a `Value` with no other clones open.

## Derived values

- `live.map(f)` — a view of `f` applied to this view's value.
- `left.zip(&right)` — a view of both values paired as `(Arc<T>, Arc<U>)`.
- `list.all()` (on a `Live<Vec<Live<T>>>`) — a view of every listed view's current value,
  collected into `Live<Vec<Arc<T>>>`. It wakes when the list itself changes and when any view
  currently in the list wakes.
- `Live::fixed(value)`, also `Live<T>::from(value)` — a view that never changes and reads as
  already closed. Use it to pass a plain value where a live one is expected.
- `Live::derived(inputs, compute)` — the general form behind `map`/`zip`/`all`: `compute` must
  read only the `Input`s given to it, or its result can go stale without a wake. `Input` is a
  type-erased handle (`From<&Live<T>>`/`From<Live<T>>`) that also keeps the input view, and
  whatever it holds, alive for as long as the derived view exists.
- `live.ptr_eq(&other)` — whether two handles name the same view (same producer or same derivation
  node).

A derived view computes its value lazily, on read, and keeps the result until an input's revision
moves. After computing, a read checks that no input moved while `compute` ran; if one did, it
computes again, so a read never mixes values from different instants of the same input. A derived
view's own `revision()` is a separate counter of how many times *it* has actually recomputed — not
a copy or sum of its inputs' revisions.

## Lifetime

- `Value::close()` closes a producer. Repeated calls are harmless. Every attached view keeps
  reading its last value forever; `is_closed()` becomes `true`; `changed()` returns `Err(Closed)`
  once no further wake can come (a final value installed by a `set`/`replace` that raced the close
  is still delivered first — see Using it).
- Dropping the last `Value` clone has the same effect as calling `close()`.
- A derived view is closed once every one of its inputs is closed.
- `Live::keep_alive` (used by producer crates, not ordinary application code — see
  below) ties an arbitrary `Arc<R>` held value's lifetime to this view; clones share one retained
  registration. On a *source* view (one following a `Value` directly), the producer closing also
  releases it, even while clones of the view are still alive, and calling it on a view whose
  producer has *already* closed drops the registration immediately, before the call even returns.

  This is how a crate that owns some other resource (a subscription's registration, say) can hand
  out a `Live<T>` that keeps that resource alive for as long as the view is held, without exposing
  a second API for it.

## API

```text
pub struct Closed;
impl std::error::Error for Closed {}

pub struct Value<T> {
    fn new(initial: T) -> Self
    fn snapshot(&self) -> Arc<T>
    fn revision(&self) -> u64
    fn capture(&self) -> Capture<T>
    fn live(&self) -> Live<T>
    fn set(&self, value: T) -> Result<(), Closed>
    fn set_notify_later(&self, value: T) -> Result<Notification<T>, T>
    fn close(&self)
    fn is_closed(&self) -> bool
}
impl<T> Clone for Value<T>

pub struct Notification<T> {
    fn notify(self)
}

pub struct Live<T> {
    fn ptr_eq(&self, other: &Live<T>) -> bool
    fn snapshot(&self) -> Arc<T>
    fn revision(&self) -> u64
    fn capture(&self) -> Capture<T>
    fn changes(&self) -> Changes
    async fn changed(&mut self) -> Result<(), Closed>
    fn is_closed(&self) -> bool
    fn keep_alive<R>(self, held: Arc<R>) -> Self // crate-author use

    fn map<U>(&self, f: impl Fn(&T) -> U + ..) -> Live<U>
    fn zip<U>(&self, other: &Live<U>) -> Live<(Arc<T>, Arc<U>)>
    fn fixed(value: T) -> Live<T>
    fn derived(inputs: impl IntoIterator<Item = Input>, compute: impl Fn() -> T + ..) -> Live<T>
}
impl<T> Clone for Live<T>
impl<T> From<T> for Live<T> // same as Live::fixed
impl Live<Vec<Live<T>>> {
    fn all(&self) -> Live<Vec<Arc<T>>>
}

pub struct Input; // From<&Live<T>>, From<Live<T>>

pub struct Capture<T> {
    fn value_arc(&self) -> Arc<T>
    fn value(&self) -> &T
    fn revision(&self) -> u64
    fn is_closed(&self) -> bool
}

pub struct Changes {
    async fn changed(&mut self) -> Result<(), Closed>
    fn is_closed(&self) -> bool
}
impl Clone for Changes
```

## Using it

### Construct a value, attach a view, wait for a change

```rust
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
use fava_live::Value;

let account = Value::new("alice".to_owned());
let live = account.live();
let mut changes = live.changes();

account.set("bob".to_owned())?;
changes.changed().await?;
assert_eq!(*live.snapshot(), "bob");
# Ok(())
# }
```

### Cloning an existing Changes cursor inherits its pending wake

```rust
# #[tokio::main]
# async fn main() {
use fava_live::Value;

let value = Value::new(0);
let live = value.live();
let mut original = live.changes();
value.set(1).unwrap(); // a wake is now pending, not yet consumed by `original`

let mut cloned = original.clone(); // starts at the exact same (unconsumed) position
cloned.changed().await.unwrap(); // sees the same pending wake `original` has
original.changed().await.unwrap(); // and `original` still observes it too, independently
# }
```

### Coalescing skips intermediate values entirely

```rust
# #[tokio::main]
# async fn main() {
use fava_live::Value;

let value = Value::new(0);
let mut live = value.live();
let retained = live.snapshot(); // held separately, to show it doesn't block the writes below

value.set(1).unwrap();
value.set(2).unwrap();
value.set(3).unwrap(); // three writes; nobody has read again yet

live.changed().await.unwrap(); // one wake for all three
assert_eq!(*retained, 0); // the old snapshot, held separately, is unaffected
assert_eq!(*live.snapshot(), 3); // the reader jumps straight to 3: 1 and 2 are never seen
# }
```

### Read value, revision and closure together with capture()

```rust
use std::sync::Arc;
use fava_live::Value;

let counter = Value::new(0);
let before = counter.capture();
assert_eq!(*before.value(), 0);
assert_eq!(before.revision(), 0);
assert!(!before.is_closed());

let retained = before.value_arc(); // clones the Arc<T> itself, not the data
assert!(Arc::ptr_eq(&retained, &before.value_arc())); // same payload instance, cheap to clone

counter.set(1).unwrap();
counter.close();

let after = counter.capture();
assert_eq!(*after.value(), 1);
assert_eq!(after.revision(), 1);
assert!(after.is_closed());
assert_eq!(*retained, 0); // held separately: unaffected by the later set/close
```

### Derive values: map, zip, and consistent reads across a switch

```rust
use std::collections::BTreeSet;
use fava_live::Value;

fn follows_of(account: &str) -> BTreeSet<String> {
    BTreeSet::from([format!("{account}-friend"), "carol".to_owned()])
}
fn mutes_of(_account: &str) -> BTreeSet<String> {
    BTreeSet::from(["carol".to_owned()])
}

let account = Value::new("alice".to_owned());
let follows = account.live().map(|account| follows_of(account));
let mutes = account.live().map(|account| mutes_of(account));
let visible = follows.zip(&mutes).map(|(follows, mutes)| {
    follows.difference(mutes).cloned().collect::<BTreeSet<_>>()
});

assert_eq!(*visible.snapshot(), BTreeSet::from(["alice-friend".to_owned()]));

account.set("bob".to_owned()).unwrap();
assert_eq!(*visible.snapshot(), BTreeSet::from(["bob-friend".to_owned()]));
```

```rust
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use fava_live::Value;

let source = Value::new(1);
let runs = Arc::new(AtomicUsize::new(0));
let counted = Arc::clone(&runs);
let doubled = source.live().map(move |value| {
    counted.fetch_add(1, Ordering::SeqCst);
    value * 2
});

source.set(2).unwrap();
source.set(3).unwrap();
source.set(4).unwrap(); // three writes, nobody has read `doubled` yet
assert_eq!(runs.load(Ordering::SeqCst), 0); // so compute() never ran

assert_eq!(*doubled.snapshot(), 8);
assert_eq!(*doubled.snapshot(), 8); // memoized: still revision-current
assert_eq!(runs.load(Ordering::SeqCst), 1);
let first_revision = doubled.revision(); // its own recompute counter: this is its first recompute

source.set(5).unwrap();
assert_eq!(*doubled.snapshot(), 10); // a real recompute now
assert_eq!(runs.load(Ordering::SeqCst), 2);
assert_eq!(doubled.revision(), first_revision + 1); // advanced by exactly one actual recompute
```

### Build a derived view directly with derived() and Input

```rust
use fava_live::{Input, Live, Value};

let left = Value::new(2);
let right = Value::new(3);
let (left_live, right_live) = (left.live(), right.live());
let sum = Live::derived([Input::from(&left_live), Input::from(&right_live)], {
    let (left_live, right_live) = (left_live.clone(), right_live.clone());
    move || *left_live.snapshot() + *right_live.snapshot()
});

assert_eq!(*sum.snapshot(), 5);
left.set(10).unwrap();
assert_eq!(*sum.snapshot(), 13); // recomputed because a declared input's revision moved

let closed: Live<i32> = Live::derived([], || 0);
assert!(closed.is_closed()); // no declared inputs: closed from the start
```

### Combine a live list of live values with all()

```rust
# #[tokio::main]
# async fn main() {
use fava_live::Value;

let alice = Value::new(1);
let carol = Value::new(10);
let list = Value::new(vec![alice.live()]);
let collected = list.live().all();
let mut changes = collected.changes();

assert_eq!(collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(), [1]);

list.set(vec![alice.live(), carol.live()]).unwrap(); // carol joins the list
changes.changed().await.unwrap();
assert_eq!(collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(), [1, 10]);

carol.set(11).unwrap(); // a value already in the list changes
changes.changed().await.unwrap();
assert_eq!(collected.snapshot().iter().map(|v| **v).collect::<Vec<_>>(), [1, 11]);
# }
```

### Pass a plain value where a live one is expected

```rust
use fava_live::Live;

let relays: Live<Vec<String>> = vec!["wss://relay.example".to_owned()].into();

assert_eq!(*relays.snapshot(), vec!["wss://relay.example".to_owned()]);
assert!(relays.is_closed());
```

### Tell two handles of the same view apart from equal values

```rust
use fava_live::Value;

let value = Value::new(7_u64);
let first = value.live();
let second = value.live(); // a second view attached to the same Value

assert!(first.ptr_eq(&first.clone())); // a clone is the same view
assert!(first.ptr_eq(&second)); // both attach to the same producer, so they're the same view

let other = Value::new(7_u64).live(); // a different producer, same current value
assert!(!first.ptr_eq(&other)); // ptr_eq says they're different, despite the equal value

let mapped_a = first.map(|value| value + 1);
let mapped_b = first.map(|value| value + 1); // a second, independent derivation
assert!(!mapped_a.ptr_eq(&mapped_b)); // each `map` call builds its own derivation node
assert!(mapped_a.ptr_eq(&mapped_a.clone()));
```

### Control when readers wake with set_notify_later() and Notification

```rust
# #[tokio::main]
# async fn main() {
use fava_live::Value;

let value = Value::new(0);
let live = value.live();
let mut changes = live.changes(); // armed before the set_notify_later below

let notification = value.set_notify_later(1).unwrap();
assert_eq!(*value.snapshot(), 1); // already current for every direct reader...
assert_eq!(*live.snapshot(), 1);

// ...but nobody has woken yet: under `biased`, `changes.changed()` is polled first; since
// nothing has woken it, it's still Pending, so selection falls through to the already-ready
// second branch instead of the panic.
tokio::select! {
    biased;
    _ = changes.changed() => panic!("woke before notify() ran"),
    () = std::future::ready(()) => {}
}

notification.notify(); // only now does the armed cursor wake
changes.changed().await.unwrap();
# }
```

`notify()` after the producer is already gone only releases the retired value:

```rust
use fava_live::Value;

let value = Value::new(0);
let live = value.live();
let notification = value.set_notify_later(1).unwrap(); // installed; notification still pending
drop(value); // the only Value clone: this closes the producer despite the pending notification

assert!(live.is_closed());
assert_eq!(*live.snapshot(), 1); // the replaced value is still visible

notification.notify(); // harmless now: only drops the retired value, wakes nobody
```

```rust
use fava_live::Value;

let value = Value::new(0);
value.close();

match value.set_notify_later(1) {
    Ok(_) => panic!("a closed producer accepted a replacement"),
    Err(rejected) => assert_eq!(rejected, 1), // the exact input, handed back unchanged
}
assert_eq!(*value.snapshot(), 0); // unchanged: the rejected value was never installed
```

### Close explicitly, or let the last Value clone drop

```rust
# #[tokio::main]
# async fn main() {
use fava_live::{Closed, Value};

let value = Value::new(0);
let mut live = value.live();
value.set(1).unwrap();
drop(value); // the only Value clone; this closes the producer, same as value.close()

assert!(live.is_closed());
assert_eq!(live.changed().await, Ok(())); // the pre-close update is still delivered once
assert_eq!(*live.snapshot(), 1);
assert_eq!(live.changed().await, Err(Closed)); // no further wake can ever come now
# }
```

### A source view's retained registration can release before its clones do

```rust
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use fava_live::Value;

struct DropFlag(Arc<AtomicBool>);
impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

// Retained while open; released by close() even though both clones below are still alive.
let dropped = Arc::new(AtomicBool::new(false));
let value = Value::new(0);
let first = value.live().keep_alive(Arc::new(DropFlag(Arc::clone(&dropped))));
let second = first.clone(); // shares the same retained registration as `first`

value.set(1).unwrap();
value.close();
assert!(dropped.load(Ordering::SeqCst)); // released by close, not by a clone drop
assert_eq!(*first.snapshot(), 1); // the view itself still reads its last value
assert_eq!(*second.snapshot(), 1);

// Attaching to an already-closed producer drops the registration immediately.
let dropped_immediately = Arc::new(AtomicBool::new(false));
value.live().keep_alive(Arc::new(DropFlag(Arc::clone(&dropped_immediately))));
assert!(dropped_immediately.load(Ordering::SeqCst));
```

### A derived view's inputs stay alive while it is held

```rust
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use fava_live::Value;

struct DropFlag(Arc<AtomicBool>);
impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

let dropped = Arc::new(AtomicBool::new(false));
let source = Value::new(0);
let held = Arc::new(DropFlag(Arc::clone(&dropped)));
let input = source.live().map(|value| *value).keep_alive(Arc::clone(&held));
drop(held);

let derived = input.map(|value| value + 1); // holds `input`, which retains the registration
drop(input);
assert!(!dropped.load(Ordering::SeqCst)); // still retained through `derived`

drop(derived);
assert!(dropped.load(Ordering::SeqCst)); // released once nothing holds it anymore
```
