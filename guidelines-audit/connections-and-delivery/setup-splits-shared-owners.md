# One fava can turn into two differently configured handles

**Confirmed difference between handles.** Configuring how many recent relay checks to remember is
supposed to set up the library instance. In Rust, it replaces only the subscription handle inside
the copy being configured. An installed router that kept the earlier copy still uses the previous
memory. Adding a store for decrypted text works the same way: old copies have no store.

For example, an app uses the suggested sequence of constructing `Fava` and then applying the
recent-check capacity. Its own later subscriptions use that capacity. A custom installed router
that retained the handle from setup can call the same public subscription operation and still use
the default. The built-in `fava-router-outbox` does retain a copy, although its current search does
not ask to skip recent checks. [fava setup](../../crates/fava/src/lib.rs#L212)
[Capacity setting](../../crates/fava/src/lib.rs#L230)
[Subscription memory replacement](../../crates/fava-subscriptions/src/lib.rs#L477)
[Encryption setting](../../crates/fava/src/lib.rs#L373)
[Documented setup order](../../docs/specs/fava.md#L745)

## Advice

Set the options once before making any caller or router handle. Keep the recent-check memory with
`fava-subscriptions` and leave the decision about how to store decrypted text with the selected
store. Existing copies of one library instance should agree on which owners they call. This
addresses Constitution II without making either setting changeable during operation.
