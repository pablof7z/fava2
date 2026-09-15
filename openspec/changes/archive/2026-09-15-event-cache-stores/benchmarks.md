# Event cache benchmark data

Generated on 2026-09-14 from worktree commit
`ac3174161c426f0a347375ab55dacc9fb7b3dcad`.

## Real relay events

Command:

```sh
tools/cargow run -p event-samples --bin fetch-events --locked -- --out tmp/bench/real.jsonl --limit 200000
```

Outcome: both relays reached EOSE before the requested 200,000-event limit.
The file contains 1,076 verified events and is 4,675,674 bytes.

| Relay | Events | Outcome |
| --- | ---: | --- |
| `wss://relay.damus.io` | 574 | EOSE |
| `wss://relay.primal.net` | 502 | EOSE |

The run did not time out. The partial count is the complete result returned by
the two relays for kinds 0, 1, 3, 5, 6, 7, 9735, 10002 and 30023.

## Signed million-event sample

The first release-mode Cargo invocation was:

```sh
tools/cargow run -p event-samples --bin sign-events --release --locked --offline -- --from tmp/bench/real.jsonl --count 1000000 --out tmp/bench/signed-1m.jsonl
```

It failed during compilation, before `sign-events` ran, because the filesystem
had only 141 MiB free. After removing only disposable Cargo and Bazel build
outputs, the release binary was built, copied temporarily outside `target`, and
run as:

```sh
tmp/bench/sign-events-runner --from tmp/bench/real.jsonl --count 1000000 --out tmp/bench/signed-1m.jsonl
```

Outcome: 1,000,000 signed events over 100,000 authors, using the real relay
file through `--from`. The output is 3,801,553,638 bytes. A separate `wc`
confirmed exactly 1,000,000 JSONL records. The temporary runner was removed
afterward; only the two data files remain in `tmp/bench`.

`--from` was not skipped and synthetic payload mode was not used.


## Before numbers (task 6.3, measured at ef6e1f5)

Full detail: `before-numbers.md` (complete 10k matrices for memory and redb); harness diff: `bench-diff.patch`.

| Store / N | Fill | Single accept p50/p99/max |
|---|---|---|
| Memory / 10k | 31.37 events/s | 54.2 / 80.2 / 164.8 ms |
| Redb / 10k | 7.45 events/s; 762 MB file | 167.3 / 762.6 / 1107.5 ms |
| Memory / 100k | incomplete: fill ran >130 min without finishing | not run |
| Redb / 100k | not started | not run |

The 100k before-matrix is unobtainable in practical time: the old
snapshot-clone-and-reindex accept is the bottleneck this change
replaces. Wall-clock cost of producing this baseline is itself a
before-number.
