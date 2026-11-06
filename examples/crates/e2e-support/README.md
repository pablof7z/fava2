# e2e-support

The disposable relay processes and the Python launcher that drive a real wire protocol against an
app under test, documented in [`live/README.md`](live/README.md). `tests/ordinary_checks.rs` is
this crate's proof that the shared fixture lifetime behaves as described there.
