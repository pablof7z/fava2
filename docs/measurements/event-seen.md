# `on_event_seen` cost per frame

Measured 2026-11-02 on an Apple M3 Max (arm64), Rust `1.99.1 (58cf8f9c3 2026-10-13)`, release
profile, on a busy machine (load average 60 to 160). Single captured runs, three rounds each,
not confidence intervals.

`on_event_seen` costs the reader one lookup of the demands' hooks under the request lock, one boxed
task through `settled` per frame that has a hook, and the hook call. A request with no
`on_event_seen` pays only the lookup.

## Reproduce

```sh
tools/cargow test -p fava-relay --release event_seen_cost -- --ignored --nocapture --test-threads=1
tools/cargow test -p fava --release --test scoped_sdk event_seen_cost -- --ignored --nocapture --test-threads=1
```

## Reader alone (`fava-relay`)

400,000 `EVENT` frames are queued before the connection is handed over; the sink and `settled`
run inline and the hook increments a counter. The clock covers the reader draining the queue.

| on_event_seen | round 0 | round 1 | round 2 |
|---|---|---|---|
| off | 235 ns/frame | 216 ns/frame | 221 ns/frame |
| on | 264 ns/frame | 257 ns/frame | 264 ns/frame |

The hook adds about 40 ns per frame (an allocation for the task and the hook list).

## Through the event worker (`fava`)

20,000 distinct signed notes through a real `FavaEvents` worker, signature check and in-memory
cache included, with `settled` queueing on the worker channel.

| on_event_seen | round 0 | round 1 | round 2 |
|---|---|---|---|
| off | 91.1 µs/frame | 90.0 µs/frame | 89.2 µs/frame |
| on | 92.0 µs/frame | 91.1 µs/frame | 90.4 µs/frame |

The hook adds about 1 µs per frame, 1% of the 90 µs the worker spends on a frame, which signature
verification dominates.
