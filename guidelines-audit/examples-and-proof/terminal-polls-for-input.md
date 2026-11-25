---
audit_concern: Unnecessary work
audit_crates: ["fava-repl"]
audit_subsystem: "Terminal Input Handoff"
audit_violation: unnecessary-work
audit_summary: "The terminal input thread polls a shared pause flag while the cursor query owns the stream."
audit_severity: Low
---

# The terminal checks a paused input flag by the clock

The input reader sleeps two milliseconds while another reader owns the cursor query. Its normal
25 ms input poll lets it hand back control. Those branches are still present at `340c9c3b`.
Signal the pause and resume directly where possible. Keep terminal-library wait constraints
local to terminal I/O.

[Reason for the handoff](../../examples/fava-repl/src/screen.rs#L18) ·
[Input reader](../../examples/fava-repl/src/screen.rs#L129) ·
[Pause and resume](../../examples/fava-repl/src/screen.rs#L200)
