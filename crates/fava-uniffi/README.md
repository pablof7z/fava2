# fava-uniffi

What every fava2 UniFFI projection shares. A crate that projects its API for Swift depends on this
crate behind its own `uniffi` feature and uses it three ways.

```rust
use std::sync::Arc;

use fava_live::{Live, Value};

uniffi::setup_scaffolding!();

#[derive(Clone, uniffi::Object)]
pub struct Profile {
    name: String,
}

// The Rust API: `fava-profile`'s `profile(&fava, key) -> Live<Option<Profile>>`, here over a
// value the example holds.
fn profile(source: &Value<Option<Profile>>) -> Live<Option<Profile>> {
    source.live()
}

// The projection, in the crate's private `uniffi` module, compiled only with its `uniffi` feature.
fava_uniffi::live!(
    /// The newest kind 0 event of one key.
    LiveProfile, Option<Profile>
);

#[derive(uniffi::Object)]
pub struct Source(Value<Option<Profile>>);

#[fava_uniffi::export(name = "profile")]
fn uniffi_profile(source: &Arc<Source>) -> Arc<LiveProfile> {
    LiveProfile::new(profile(&source.0))
}

fn main() {
    let source = Arc::new(Source(Value::new(None)));
    let live = uniffi_profile(&source);
    assert!(live.snapshot().is_none());
    source.0.set(Some(Profile { name: "alice".into() })).unwrap();
    assert_eq!(live.snapshot().unwrap().name, "alice");
}
```

- **Runtime.** One multi-thread Tokio runtime starts with the first projected call. `export`
  replaces `#[uniffi::export]`: it runs each function and method with the runtime entered, so a
  call that spawns finds a runtime as it does in a Rust app, and polls each `async` call with the
  runtime entered. Swift sees no runtime. A projected `async` call is bounded and does not wait
  for something that may never come: Swift never cancels the Rust future (UniFFI's Swift bindings
  do not pass task cancellation on), so an open-ended wait is a live value.
- **Live values.** `live!` declares the object that projects one `Live<T>` or `Live<Option<T>>`
  (a list has no form: it would cross every element per change, so it reaches Swift as its own
  steps, below; `live!(Name, copy bool)` projects a `Live` of a plain `Copy` value, whose
  snapshot is the value itself):
  `snapshot()` is the current value as a handle (`nil` for `None`), and `listen(listener)` returns
  a `Listening` and calls the listener's async `changed()` after changes. A wake carries no value;
  the listener reads `snapshot()` again. Changes that land while a wake is being handled give one
  more wake. The `Listening` holds the wake task: dropping it stops the wakes.
- **Other deliveries.** A projection whose foreign listener receives the changes themselves, not
  a wake (a feed's steps), starts its task with `listening(task)`: it runs on the same runtime
  and its `Listening` aborts it when Swift drops it.
- **A feature that hangs off `Fava`.** Rust spells it as an extension trait in the owning crate
  (`fava.profile(key)`, `use fava_profile::FavaProfile`), and Swift as an extension in that crate's
  `swift/` (`extension Fava { func profile(_ key: PublicKey) -> LiveProfile }`). UniFFI 0.32.2
  writes every top-level function `public` and cannot export a method on a type another crate
  defines, so the projected function is the extension's body and would be a second door. The
  crate's `uniffi.toml` lists it under `[bindings.swift] package_functions = ["packageProfile"]`
  (a key of the patched `third_party/uniffi_bindgen`), and the generated declaration is
  `package func`: visible to the package's `Fava` target, where the extension lives, and to no app.
- **Swift.** `swift/Live.swift` turns a projected live value into an `@Observable` the main actor
  reads. It is the only Swift here and it keeps no state but the current handle.

Everything a projection declares is private to the crate's `uniffi` module. UniFFI's generated glue
lives in that module and reaches it; a Rust app sees none of it, even with the feature on.

The listener takes its change cursor before `listen` returns, so a caller that listens first and
reads second never loses a change.
