# fava-live

Shared values that change, and values derived from them.

A `Value<T>` is the producer: it holds the current value and sets new ones. A
`Live<T>` is a view: `snapshot()` reads the current value, and `changes()`
wakes when it may have changed. A wake carries no value; read again.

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

## Derived values

- `live.map(f)` applies `f` to the value.
- `left.zip(&right)` pairs two values.
- `list.all()` turns a live list of live values into a live list of their
  values. It also follows each listed value, and the list itself.
- `Live::fixed(value)` never changes. Use it where a live value is expected,
  such as a fixed set of relays.
- `Live::derived(inputs, compute)` is the general form. `compute` must read
  only the given inputs.
- `live.ptr_eq(&other)` reports whether two handles are the same view. A false
  result says nothing about whether their values are equal.

```rust
# use std::collections::BTreeSet;
# use fava_live::Value;
# fn follows_of(account: &str) -> BTreeSet<String> {
#     BTreeSet::from([format!("{account}-friend"), "carol".to_owned()])
# }
# fn mutes_of(_account: &str) -> BTreeSet<String> {
#     BTreeSet::from(["carol".to_owned()])
# }
# let account = Value::new("alice".to_owned());
let follows = account.live().map(|account| follows_of(account));
let mutes = account.live().map(|account| mutes_of(account));
let visible = follows.zip(&mutes).map(|(follows, mutes)| {
    follows.difference(mutes).cloned().collect::<BTreeSet<_>>()
});
# assert_eq!(*visible.snapshot(), BTreeSet::from(["alice-friend".to_owned()]));
```

- **Computed when read.** A derived value runs its function when read, and
  reuses the result until an input changes. If nobody reads it, the function
  does not run. A change only tells readers "read again".
- **No mixed inputs.** After computing, a read checks that no source moved
  during the read. If one did, it computes again. When the account switches
  from Alice to Bob, a read of `visible` gives Alice's follows minus Alice's
  mutes, or Bob's minus Bob's, never Bob's follows minus Alice's mutes.
- **Inputs stay alive.** A derived value holds its inputs, and whatever they
  hold, until it is dropped. A value derived from a subscription keeps that
  subscription and its REQs alive.

`Value::close` ends a producer. Views keep the last value, and `changed()`
returns `Closed`. A derived value is closed once all its inputs are.
