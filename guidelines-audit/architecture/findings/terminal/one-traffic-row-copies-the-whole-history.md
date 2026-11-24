# Opening one traffic frame copies the whole log

**Source-confirmed.** The traffic card offers an action to print the selected frame's raw text.
The action calls the same `entries` field used to export the entire log. That field serializes
the retained history under the record lock and converts it into an owned list. The value walker
then extracts the selected entry. Opening frame 8 therefore revisits all 8,000 entries if the
log has grown that large. Recording and this inspection use the same lock.
[History append](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L71-L98) ·
[Frame action](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L435-L469) ·
[Whole-log conversion](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L537-L563) ·
[List indexing](../../../../examples/fava-repl/src/value.rs#L587-L608)

**Advice.** Look up the selected frame in the log that owns it, and copy only that frame for
display. Leave full-history export available for an explicit `entries` read. The audit did not
measure the lock delay.
