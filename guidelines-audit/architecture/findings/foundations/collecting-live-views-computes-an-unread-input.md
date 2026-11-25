---
audit_concern: Unnecessary work
audit_crates: ["fava-live"]
audit_subsystem: "Collected Live Values"
audit_violation: unnecessary-work
audit_summary: "Collecting live values computes the outer source before the result is read."
audit_severity: Medium
---

# Collecting live views computes an input before anyone reads it

`Live::all` arms a cursor at construction. Resolving its dynamic dependencies snapshots and
computes the outer view before anyone reads the collected result. Cloning also arms a cursor and
recomputes a changed outer view.

Consider arming the cursor on demand. Preserve its current-position behavior and subscribe to the
outer producer before reading child views.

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

[Collection setup](../../../../crates/fava-live/src/derived.rs#L394-L407) ·
[Derived handle setup](../../../../crates/fava-live/src/derived.rs#L229-L238) ·
[Dependency refresh](../../../../crates/fava-live/src/lib.rs#L650-L665) ·
[Clone](../../../../crates/fava-live/src/lib.rs#L841-L864) ·
[Promise about reading](../../../../docs/specs/live-values.md#L525-L535)
