# fava-delivery-bench

Measures the time from an event entering `FavaEvents::input()` to every interested
`fava-observations` observer receiving it. It runs the real `fava-events` worker, the real
observation registry and a real store (SQLite or memory). Use it to re-measure after a change to
`fava-events`, `fava-observations` or the store, and to check the delivery figures in
[events](../../docs/specs/events.md) A55 and [event-store](../../docs/specs/event-store.md) A51.

## Run

Use an optimized build; debug numbers are meaningless. Run from the repository root.

```sh
tools/bazelw run -c opt //benchmarks/fava-delivery-bench:fava-delivery-bench -- sqlite mix 100,1000,10000
PACE_SLEEP_US=200 tools/bazelw run -c opt //benchmarks/fava-delivery-bench:fava-delivery-bench -- sqlite every 100,1000
RELAY=1 tools/bazelw run -c opt //benchmarks/fava-delivery-bench:fava-delivery-bench -- memory all 1000 1000 2000
```

Arguments: `<sqlite|memory> <scenario|every|a,b,...> <N,N,...> [paced=1000] [burst=2000]`

- `N` is a comma list of observer counts; each scenario runs once per count.
- `every` runs all five scenarios.
- `paced` events are sent one at a time, each timed until its last matching observer has been called.
  50 warm-up events precede them and are not counted.
- `burst` events are sent back to back with no waiting. At `N` of 10,000 and above the burst is
  capped at 500, because held memory grows with observers times events.

Environment:

- `PACE_SLEEP_US=<n>` sleeps `n` microseconds before each paced event, so the worker has gone
  back to sleep. Without it the worker is still hot from the previous event. Use it for
  latency figures.
- `RELAY=1` marks each arrival as coming from a relay, so `fava-events` verifies its signature.
  Without it arrivals carry no relay and skip verification.

## Scenarios

Events are signed by one of 500 test authors. Only `mix` varies kind, author and tags.

- `all`: every observer wants every kind-1 event. Every event reaches all `N`.
- `one_indexed`: observer 0 wants author 0; the others want other authors. One match per event.
- `one_candidate`: every observer filters on author 0, but only observer 0 has the event's
  kind. All `N` are candidates through the author index; one passes.
- `one_broad`: observer 0 wants kind 1; the others have only a `since` far in the future, so no
  index anchors them. One match per event.
- `mix`: a realistic population. Per 50 observers: 25 follow 20 authors for kinds 1, 6, 7; 15 follow
  one author for kinds 0, 1; 5 want mentions of one of 200 users for kinds 1, 7; 4 want one of 100
  hashtags; 1 wants all kind-1 events. Events are 70% kind 1, 20% kind 7, 10% kind 6.

A match count is also computed independently with `matches_filter`; `burst_cbs` must equal
`burst_expected`.

## Output

One comma-separated line per run: `backend,scenario,N,` then `name=value` columns. Times are
microseconds.

- `match_avg`: observers receiving an average paced event.
- `paced_n`, `lat_p50_us`, `lat_p99_us`, `lat_max_us`: latency of paced events that match at least
  one observer, from `record` to the last expected callback.
- `zero_match_p50_us`, `zero_n`: the same for paced events that match nobody, timed until the
  worker has handled them.
- `burst_n`, `burst_worker_us_per_ev`, `burst_ev_per_s`: worker time per event for the unpaced burst.
- `send_only_us_per_ev`: cost to the caller of queueing one event.
- `flushed_us_per_ev`, `flushed_ev_per_s`: time until the store writer has finished the burst.
  The benchmark then checks that the backend holds the last event.
- `cb_per_s`: observer callbacks per second during the burst.
- `cache_write_us`, `cache_deleted_us`, `cache_latest_us`, `cache_query_us`: per-event time the
  worker spends in each store-cache call.
- `reg_ms_total`, `reg_bytes_per_obs`: registering the `N` observers.
- `held_bytes_per_delivery`, `mb_after_burst`: memory still held after delivery.
- `burst_cbs`, `burst_expected`: callbacks seen and callbacks expected.

## Reference numbers

One machine, one day: 2026-11-02, M3 Max, release build, SQLite in WAL mode, p50 microseconds,
paced.

| observers | `mix` | `all` |
|---|---|---|
| 100 | 3.8 | 25 |
| 1,000 | 16 | 267 |
| 10,000 | 238 | 4,167 |

- Delivery costs about 250 to 480 ns per matching observer.
- The SQLite writer sustains 17,000 to 20,000 events/s.
- With `RELAY=1` each arrival costs about 37 µs more, essentially signature verification.

These are one machine's numbers. Re-measure on the machine you are deciding on.
