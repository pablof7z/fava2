---
audit_concern: Verification
audit_crates: []
audit_subsystem: "Showcase · Scroll Measurement Clock"
audit_violation: verification-gap
audit_summary: "The scroll timing helper drops the date and can report negative elapsed time across midnight."
audit_severity: Low
---

# A scroll measurement can report negative elapsed time

`mach_to_ms` strips the date and offset from wall time before deriving the monotonic scale. In the
helper reproduction below, two seconds across midnight and 1,000 ticks yielded −86,398 ms per tick.
No existing run was shown to cross midnight.

Parse the complete timestamps or use a direct monotonic conversion. Report an unavailable scale for
insufficient or nonpositive samples.

```python
[{"timestamp": "2026-11-23 23:59:59.000+0000", "machTimestamp": 100},
 {"timestamp": "2026-11-24 00:00:01.000+0000", "machTimestamp": 1100}]
```

[Time conversion and application](../../../../examples/fava-showcase/measure/signposts.py#L41-L69) ·
[Summary](../../../../examples/fava-showcase/measure/signposts.py#L97-L126)
