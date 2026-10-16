# fava-live

Shared observation of values that change while an app holds them, and values derived from other
live values. Every owner of changing state across fava2 (the current account, a subscription's
results, a protocol crate's follow set, a relay's connection state) shows it as a `Live<T>`, so a
reader always reads the same way regardless of which crate produced the value.

## State

- A `Value<T>` is the producer: it holds one current immutable value, a monotonic revision, and
  whether it has closed. `Value::new(initial)` creates one. `Value` is a cheap `Clone`: clones
  share the same underlying producer, so `set`/`replace`/`close` through any clone is visible to
  every other clone and every attached view. The producer stays open while any `Value` clone is
  alive; dropping the last clone closes it the same as an explicit `close()`.
- A `Live<T>` is a view: either a *source* view following one `Value` (`Value::live()`), or a
  *derived* view computed from other views (`Live::map`, `Live::zip`, `Live::all`,
  `Live::derived`). `Live` is also `Clone`; a clone gets its own independent wake cursor starting
  at the clone's current value, not the original's history.
- A `Changes` is a type-erased, wake-only cursor taken from a view with `Live::changes()`. It
  carries no value and starts at the view's current value, so it does not wake for changes made
  before it was taken.
- A `Level<T>` is one coherent snapshot: a value, its revision, and whether the producer had
  closed, all read together so they can never disagree with each other.
- `Closed` is the error every wait and every rejected write returns once a producer has closed for
  good; it implements `std::error::Error`.

## Change signals

A wake means only "this may have changed, read again"; it never carries the new value, and a
derived view wakes whenever any of its inputs wakes even if its own computed result would not
change (see Derived values). `Value::set(value)` installs a value and wakes every attached view
immediately; it returns `Err(Closed)` once the producer has closed, without touching the current
value. Several `set` calls that land before a reader gets to check again coalesce into one wake;
no update is ever silently skipped from the value readers eventually see, only the intermediate
wake-ups are. Each view's `changed()` is a separate cursor: two views (or a view and its clone)
each see only wakes that happen after they were created.

`Value::replace(value)` installs the value the same way but returns a `Notification` instead of
waking anyone; nothing wakes until `notification.notify()` runs. This lets an owner finish its own
multi-step transition (for example, updating more than one related piece of state) before readers
see any of it move. Dropping a `Notification` without calling `notify()` leaves the new value
installed but never wakes anyone for it — a later wake (from some other `set`/`replace`/`notify`)
still picks up the latest value, since reads always read the current level, not a queued one.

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
  node). `false` says nothing about whether their current values are equal.

A derived view computes its value lazily, on read, and keeps the result until an input's revision
moves; if nobody reads it, `compute` never runs. After computing, a read checks that no input
moved while `compute` ran; if one did, it computes again, so a read never mixes values from
different instants of the same input (reading a `zip` of "follows" and "mutes" derived from one
switching account never returns Bob's follows next to Alice's mutes).

## Lifetime

- `Value::close()` closes a producer. Repeated calls are harmless. Every attached view keeps
  reading its last value forever; `is_closed()` becomes `true`; `changed()` returns `Err(Closed)`
  once no further wake can come (a final value installed by a `set`/`replace` that raced the close
  is still delivered first — see Using it).
- Dropping the last `Value` clone has the same effect as calling `close()`, even if `close()` is
  never called explicitly: views keep working because each one holds its own state, not a
  borrow of the `Value`.
- A derived view is closed once every one of its inputs is closed; a `derived` built with no
  inputs starts out already closed.
- `Live::retain_registration` (used by producer crates, not ordinary application code — see
  below) ties an arbitrary `Arc<R>` registration's lifetime to this view: it is dropped once the
  view is dropped, or immediately once the underlying producer is already closed. This is how a
  crate that owns some other resource (a subscription's registration, say) can hand out a
  `Live<T>` that keeps that resource alive for as long as the view is held, without exposing a
  second API for it.

## API

```text
pub struct Closed;
impl std::error::Error for Closed {}

pub struct Value<T> {
    fn new(initial: T) -> Self
    fn snapshot(&self) -> Arc<T>
    fn revision(&self) -> u64
    fn level(&self) -> Level<T>
    fn live(&self) -> Live<T>
    fn set(&self, value: T) -> Result<(), Closed>
    fn replace(&self, value: T) -> Result<Notification<T>, T>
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
    fn level(&self) -> Level<T>
    fn changes(&self) -> Changes
    async fn changed(&mut self) -> Result<(), Closed>
    fn is_closed(&self) -> bool
    fn retain_registration<R>(self, registration: Arc<R>) -> Self // crate-author use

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

pub struct Level<T> {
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

`fava-live` depends only on `tokio` (for `tokio::sync::watch`), and has no runtime of its own
beyond that channel.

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

### Read value, revision and closure together with level()

`level()` is the one call that can't disagree with itself: a plain `snapshot()` followed by
`is_closed()` could observe a close in between the two reads, but `level()` can't.

```rust
use fava_live::Value;

let counter = Value::new(0);
let before = counter.level();
assert_eq!(*before.value(), 0);
assert_eq!(before.revision(), 0);
assert!(!before.is_closed());

counter.set(1).unwrap();
counter.close();

let after = counter.level();
assert_eq!(*after.value(), 1);
assert_eq!(after.revision(), 1);
assert!(after.is_closed());
```

### Derive values: map, zip, and consistent reads across a switch

`visible` below reads `follows` and `mutes`, both derived from the same `account`. A derived read
never mixes two different values of a shared input, so switching accounts mid-flight never
produces Bob's follows minus Alice's mutes.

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

A derived value's function runs only when read, and only once per batch of upstream changes:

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
```

### Combine a live list of live values with all()

`all()` tracks both levels of change: a new entry added to the list, and a later change to a
value already in the list.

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

`fixed`/`From` are for call sites that take a `Live<T>` generically but have nothing changing to
give it — a fixed relay set, say. A fixed view reads as already closed: there is nothing more it
could ever wake for.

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

### Control when readers wake with replace() and Notification

`set` wakes immediately; `replace` lets the caller finish other work first and wake everyone in
one step afterward.

```rust
use fava_live::Value;

let value = Value::new(0);
let mut live = value.live();

let notification = value.replace(1).unwrap(); // installed, nobody woken yet
assert_eq!(*value.snapshot(), 1); // the new value already reads back as current

notification.notify(); // wakes every attached view now
```

### Close explicitly, or let the last Value clone drop

A closed producer's views keep their last value forever and report closure honestly; a wake that
was already in flight when the close happened still delivers its value before reporting `Closed`.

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

### A derived view's inputs stay alive while it is held

Holding a derived value holds its inputs, and whatever they hold, until the derived value itself
is dropped — the same reason a `Live<BTreeSet<PublicKey>>` derived from a follow-list subscription
keeps that subscription's underlying work alive while anyone still holds the derived value.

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
let input = source.live().map(|value| *value).retain_registration(Arc::clone(&held));
drop(held);

let derived = input.map(|value| value + 1); // holds `input`, which retains the registration
drop(input);
assert!(!dropped.load(Ordering::SeqCst)); // still retained through `derived`

drop(derived);
assert!(dropped.load(Ordering::SeqCst)); // released once nothing holds it anymore
```
