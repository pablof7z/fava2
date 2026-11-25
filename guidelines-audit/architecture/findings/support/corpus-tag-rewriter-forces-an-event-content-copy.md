---
audit_concern: Unnecessary work
audit_crates:
  - event-samples
audit_subsystem: Corpus Tag Rewriting
audit_violation: unnecessary-work
audit_summary: "Rewriting corpus tags clones event content that the tag helper never uses."
audit_severity: Low
---

# Rewriting corpus tags forces an unrelated event content copy

`event-samples` clones each owned content string before sending the template to `rewrite_tags`,
which uses only kind and tags.

Pass kind and tags to the helper and move the content into `EventBuilder`. Keep corpus reference
selection in `event-samples`.

[Tag rewriter](../../../../examples/crates/event-samples/src/lib.rs#L254-L294) ·
[Corpus loop](../../../../examples/crates/event-samples/src/lib.rs#L332-L357)
