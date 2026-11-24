# Collecting live views computes an input before anyone reads it

**Reproduced through public live operations.** When a derived list of views is passed to
`Live::all`, construction immediately makes a change cursor. To attach that cursor, the
dynamic dependency read calls `snapshot` on the outer list. It therefore computes the mapped
outer value even if nobody reads the collected result. Cloning an existing result creates another
fresh cursor and repeats the outer compute if its inputs have changed.
[Collection setup](../../../../crates/fava-live/src/derived.rs#L394-L407) ·
[Derived handle setup](../../../../crates/fava-live/src/derived.rs#L229-L238) ·
[Dependency refresh](../../../../crates/fava-live/src/lib.rs#L650-L665) ·
[Clone](../../../../crates/fava-live/src/lib.rs#L841-L864)

The current design says derived work happens when read and an unread value does no work. The
result's own computation remains lazy. The problem is when its support work forces an input
computation. The distinction matters for a list obtained by a nontrivial mapping.
[Promise about reading](../../../../docs/specs/live-values.md#L525-L535)

```rust
use fava_live::Value;
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

let calls = Arc::new(AtomicUsize::new(0));
let counted = calls.clone();
let child = Value::new(7u8);
let outer = Value::new(vec![child.live()]);
let mapped = outer.live().map(move |members| {
    counted.fetch_add(1, Ordering::SeqCst);
    members.clone()
});
assert_eq!(calls.load(Ordering::SeqCst), 0);
let result = mapped.all();
assert_eq!(calls.load(Ordering::SeqCst), 1);
outer.set(vec![child.live()]).unwrap();
let _clone = result.clone();
assert_eq!(calls.load(Ordering::SeqCst), 2);
```

**Keep or cut.** Explore arming the dynamic cursor when it is actually needed. Preserve the
documented current-position behavior and the ordering that subscribes to the outer producer
before reading child views. If observing topology is intended to count as a read of the input,
publish that narrower contract and keep cloning from silently doing that work whenever possible.
