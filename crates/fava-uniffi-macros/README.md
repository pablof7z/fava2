# fava-uniffi-macros

The `export` attribute of `fava-uniffi`. Use it through `fava_uniffi::export`, not from this crate.

A proc-macro crate cannot also hold the runtime, so the attribute lives here and `fava-uniffi`
re-exports it. See [fava-uniffi](../fava-uniffi/README.md).
