# The follows design teaches an earlier way to read and publish

**Confirmed documentation conflict.** The main protocol design tells the app to use the free
`follows(&fava, authors)` function and to finish an edited contact list with
`finalize(scope.signer())`. The crate exposes `fava.follows(authors)` through an extension, and
the list is a draft converted for use by ordinary publication. The crate's example shows that
conversion explicitly. Copying the design example gives the app calls it cannot make and suggests
that it must select a signer to prepare a list.
[Protocol design](../../docs/specs/protocols.md#L1233) ·
[Public follows read](../../crates/fava-follows/src/lib.rs#L12) ·
[Draft conversion](../../crates/fava-follows/src/lib.rs#L153)

**Advice.** Bring the design forward to the current read and publication operations. Refer to the
crate's runnable example for the details. Keep the older names in the historical decision trail
when they explain how the design changed. This concerns principles III and V.
