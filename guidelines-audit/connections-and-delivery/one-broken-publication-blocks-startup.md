# An interrupted save can prevent the whole library from reopening

**Confirmed failure path from source.** `fava-publications-store-json` overwrites a publication
file directly. At startup it reads all the files into one result. An unreadable or incomplete
record makes that entire load fail, and then `Fava::new` fails too.

The publication policy allows losing a later update. A failed overwrite can do more: for example,
if a previous complete file is truncated just before a write is interrupted, a later start can
reject every pending publication, even with another valid file beside it. This is a consequence
of the write and load paths. The review did not reproduce an actual disk interruption.
[JSON load and save](../../crates/publications-store/json/src/lib.rs#L29)
[Library startup](../../crates/fava/src/lib.rs#L178)
[Storage decision A17](../../docs/specs/publications.md#L1672)

## Advice

Make replacing a publication file indivisible inside the JSON store so interruption can leave the
last complete record in place. Keep the choice of what to do with already unreadable records
explicit. Constitution II and IV put file integrity in the adapter.
