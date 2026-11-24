# A scroll measurement can report negative elapsed time

**Reproduced on the measurement helper.** The scroll report estimates a conversion from monotonic
timestamps by subtracting two wall-clock readings. It strips the date and time-zone offset before
subtracting. Two samples at `23:59:59` and `00:00:01` on consecutive days therefore showed
`-86398.0` milliseconds per tick for a deliberately chosen gap of 1,000 ticks, even though the
clock advanced by two seconds. The same scale feeds every reported duration and percentile.
The existing measurements were not rerun or shown to cross midnight.
[Time conversion and application](../../../../examples/fava-showcase/measure/signposts.py#L41-L69) ·
[Summary](../../../../examples/fava-showcase/measure/signposts.py#L97-L126)

The focused check imported the existing helper and called `mach_to_ms` with these two events:

```python
[{"timestamp": "2026-11-23 23:59:59.000+0000", "machTimestamp": 100},
 {"timestamp": "2026-11-24 00:00:01.000+0000", "machTimestamp": 1100}]
```

**Keep or cut.** Keep unit conversion with the measurement reader. Use the complete timestamp or
a direct monotonic-clock conversion if the log exposes it. A one-sample file cannot establish a
scale, and a nonpositive scale cannot establish elapsed time. Report measurements as unavailable
when a scale cannot be derived.
