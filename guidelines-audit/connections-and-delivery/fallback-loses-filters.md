# Fallback routing can lose a whole filter

**Confirmed source behavior with a custom router.** `fava-router-fallback` credits an author for
the whole read if an earlier router covers that author anywhere. A read may contain two different
filters for the same author. Covering one leaves the other open, but fallback can skip both.

For example, put one filter for Alice's notes and a second for Alice's reactions in the same read.
A valid earlier router offers a relay for Alice's notes and says it covers Alice. Fallback collects
Alice as covered from all earlier destinations before looking at either filter. It drops the
reactions filter too. The router contract supplies the actual filters with each destination, and
the design promises that fallback takes the work earlier routers leave. Existing fallback
examples exercise partial author coverage and authorless filters separately.
[Router contract](../../crates/fava-routing/src/lib.rs#L77)
[Fallback decision](../../crates/routers/fallback/src/lib.rs#L86)
[Fallback examples](../../crates/routers/fallback/src/tests.rs#L88)
[Routing design](../../docs/specs/routing.md#L1113)

## Advice

Give fallback credit for the part of each filter an earlier destination actually carries, with
publication coverage left as its separate job. First check the two-filter example through the
normal read path. Keep filter meaning with the owner that already knows how to compare filters.
Constitution II and III favor one answer to what work a destination covers.
