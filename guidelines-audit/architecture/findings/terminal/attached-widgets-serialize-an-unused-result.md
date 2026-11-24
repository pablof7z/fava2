# Attaching a terminal widget also serializes its unused text result

**Source-confirmed.** The evaluator converts a statement's value into JSON whenever its output
is enabled, before deciding whether a live widget represents that value. The final branch drops
that JSON when a widget was attached. This may invoke the native object's render operation,
which for a feed snapshots and serializes the events and relay rows. The card displays them
through its own typed read path.
[Result serialization and widget decision](../../../../examples/fava-repl/src/engine.rs#L1183-L1248) ·
[Native values invoke their renderer](../../../../examples/fava-repl/src/value.rs#L533-L549) ·
[Feed result JSON](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L187-L194) ·
[Feed object's renderer](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L243-L267)

**Advice.** Decide which output to use before converting the value. Preserve the same JSON
when printing it and the same card when drawing it. This removes an unused rendering step
without changing how either output is formatted.
