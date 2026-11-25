---
audit_concern: Unnecessary work
audit_crates:
  - fava-repl
audit_subsystem: Feed Card Rendering
audit_violation: unnecessary-work
audit_summary: "The feed card copies hidden event handles each time it computes visible rows or counts."
audit_severity: Low
---

# The feed card copies history it will not draw

The feed card computes a hold-back position and copies all remaining event handles for each height,
chip, and draw calculation. A collapsed card needs only a count; drawing uses at most ten rows.

Return the count and position and read visible rows from the existing snapshot.

[Feed hold-back rule](../../../../examples/fava-repl/modules/fava_feed/held.rs#L23-L62) ·
[Count reads the same full result](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L167-L184) ·
[Card limit and rendering](../../../../examples/fava-repl/modules/fava_feed/feed_card.rs#L22-L25) ·
[Chip, height, and drawing](../../../../examples/fava-repl/modules/fava_feed/feed_card.rs#L64-L113) ·
[Screen frame preparation](../../../../examples/fava-repl/src/screen.rs#L667-L686)
