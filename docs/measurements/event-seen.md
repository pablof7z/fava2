# `on_event_seen` cost per frame

Measured 2026-11-02 on an Apple M3 Max (arm64), Rust `1.99.1 (58cf8f9c3 2026-10-13)`, release
profile, on a busy machine (load average 11 to 18 at the start; the first capture, below, ran at 60
to 160). Single captured runs, three rounds each, not confidence intervals.

`on_event_seen` costs the reader one lookup of the demands' hooks under the request lock, one boxed
continuation that rides with the event into `EventInput::record` (no second channel send; the
previous design queued a `settled` task per frame that had a hook, a second send), and the hook
call. A request with no `on_event_seen` pays only the lookup and passes no continuation.
([Relays](../specs/relays.md) A50.)

## Reproduce

The captured runs used these commands in their historical tree:

```sh
tools/cargow test -p fava-relay --release event_seen_cost -- --ignored --nocapture --test-threads=1
tools/cargow test -p fava --release --test scoped_sdk event_seen_cost -- --ignored --nocapture --test-threads=1
```

Run the current diagnostics through Bazel from the repository root:

```sh
tools/bazelw test -c opt //crates/fava-relay:tests --nocache_test_results --test_output=streamed \
  --test_arg=event_seen_cost --test_arg=--ignored --test_arg=--nocapture --test_arg=--test-threads=1
tools/bazelw test -c opt //crates/fava:scoped-sdk --nocache_test_results --test_output=streamed \
  --test_arg=event_seen_cost --test_arg=--ignored --test_arg=--nocapture --test_arg=--test-threads=1
```

## Reader alone (`fava-relay`)

400,000 `EVENT` frames are queued before the connection is handed over; the sink runs inline and
calls the continuation, and the hook increments a counter. The clock covers the reader draining
the queue.

| on_event_seen | round 0 | round 1 | round 2 |
|---|---|---|---|
| off | 235 ns/frame | 247 ns/frame | 224 ns/frame |
| on | 238 ns/frame | 248 ns/frame | 236 ns/frame |

The hook adds about 1 to 12 ns per frame (one allocation for the continuation and the hook list),
down from about 40 ns with the `settled` task (previous capture: off 235, 216, 221; on 264, 257,
264 ns/frame).

## Through the event worker (`fava`)

20,000 distinct signed notes through a real `FavaEvents` worker, signature check and in-memory
cache included.

| on_event_seen | round 0 | round 1 | round 2 |
|---|---|---|---|
| off | 89.2 µs/frame | 89.0 µs/frame | 89.2 µs/frame |
| on | 88.8 µs/frame | 89.0 µs/frame | 89.2 µs/frame |

The hook is below the noise of the 89 µs the worker spends on a frame, which signature
verification dominates (previous capture: the hook added about 1 µs, off 91.1, 90.0, 89.2; on 92.0,
91.1, 90.4 µs/frame).
