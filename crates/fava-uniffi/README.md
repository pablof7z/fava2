# fava-uniffi

What every fava2 UniFFI projection shares. A crate that projects its API for Swift depends on this
crate behind its own `uniffi` feature and uses it three ways.

```rust,ignore
// crates/fava-profile/src/uniffi.rs, compiled only with the `uniffi` feature
fava_uniffi::live!(
    /// The newest kind 0 event of one key.
    pub LiveProfile, Profile
);

#[fava_uniffi::export(name = "profile")]
pub fn uniffi_profile(fava: &Arc<Fava>, key: PublicKey) -> Arc<LiveProfile> {
    LiveProfile::new(crate::profile(fava, key))
}
```

- **Runtime.** One multi-thread Tokio runtime starts with the first projected call. `export`
  replaces `#[uniffi::export]`: it runs each function and method with the runtime entered, so a
  call that spawns finds a runtime as it does in a Rust app, and polls each `async` call with the
  runtime entered. Swift sees no runtime.
- **Live values.** `live!` declares the object that projects one `Live<T>`: `snapshot()` is the
  current value as a handle, and `listen(listener)` returns a `Listening` and calls the
  listener's async `changed()` after changes. A wake carries no value; the listener reads
  `snapshot()` again. Changes that land while a wake is being handled give one more wake. The
  `Listening` holds the wake task: dropping it stops the wakes.
- **Swift.** `swift/Live.swift` turns a projected live value into an `@Observable` the main actor
  reads. It is the only Swift here and it keeps no state but the current handle.

The listener takes its change cursor before `listen` returns, so a caller that listens first and
reads second never loses a change.
