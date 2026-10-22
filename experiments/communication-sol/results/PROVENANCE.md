# Measurement provenance

This landing applies the [primary assessment](../PRIMARY-ASSESSMENT.md), originally preserved
from `/tmp/fava2-communication-evidence-assessment.md`, original SHA-256
`cd7fea399d5e10f47e1b4bf00a405ab7b96b22f7e3b6e497ca45ea4931db3b86`.
The independent comparative review is advisory; these are research artifacts, not approved
architecture. This SOL landing corrected reports without running a new measurement or changing
production code.

On 2026-10-22, event terminology was updated in the source snapshots, plan, report keys and
prose without rerunning the experiment or changing any measurements. Recorded source,
manifest and executable hashes below and in process reports identify the original measured
inputs. [SHA256SUMS](SHA256SUMS) records the current edited files.

## Preserved inputs

Every retained process report records repository revision
`fd9e4d1c2df693317ec9445c21cd94de1612abe6`. The runner includes
`crates/fava-events/src/matcher.rs` from that revision, SHA-256
`cf88501e715915864977b325c65792717929c95badc19d9ce49e2793d2b3f5d1`.
The included matcher is not part of the standalone runner snapshot; recreating the source requires
that repository input as well.

[manifest.json](../manifest.json) is the plan with updated event labels, original SHA-256
`73761b875402285d53080fc95718f2737b81215e6d552a1126b13be08c6eeba9`.
The runner hardcodes its actual fixture; it hashes this manifest but does not execute the complete
manifest matrix. Its selection limit, fact mix, four writers and required semantic coverage must
not be read as measurements. The executed layout and omissions are in
[the runner report](../runner/README.md) and [MEASURED.md](MEASURED.md).

[Cargo.lock](../runner/Cargo.lock), SHA-256
`03d524ff88cbedcc202c177d02e95652bfad30f7e3b130597c9372f068d05d46`, preserves the resolved
dependencies. The reports with complete hashes identify Rust 1.90.0, Tokio 1.53.1 and nostr 0.45.3,
release builds and four runtime workers. Raw commands, dirty status and host observations remain
in each process report. Build commands and process order are recorded in the runner report; they
were inspected for this landing, not rerun.

## Source and result groups

| Result group | Source snapshot and original SHA-256 | Recorded executable SHA-256 |
| --- | --- | --- |
| Fifteen performance reports and `smoke-final.json` | [measured-source.rs](measured-source.rs), `af600481b983be9e1ca19b6f1c81d7852eddc4e74d57c9b6bf1d798ea9d76d0f` | `a042169fda1ebd2d4f8da3959feb67132e24d15da9ee2f8d220cc46c855eff79` |
| `completion-real-relay-list.json` | [runner/src/main.rs](../runner/src/main.rs), `e20acd68e3bb40c149a863551f27d9e96108453b827a9a07cf2ab32559fe3db0` | `31ca319dd0df98d4d7054806b8070b1f45b9a9bd0dbdf60ffe7cad38f8540667` |
| Preliminary `smoke.json` | Not established: source hash absent | Not recorded |

The fifteen performance reports are:

- `representative-off-{1,2,3}.json`, `representative-slow-{1,2,3}.json` and `representative-fast-1.json`;
- `sweep-5000-1.json`, `sweep-10000-{1,2,3}.json` and `sweep-20000-{1,2,3}.json`;
- `forced-events-stall.json`.

The completion source differs from the measured source only in its smoke completion fixture and
destination reporting: it constructs a signed kind-10002 event with an `r` write-relay tag and
reports extracted destinations. That does not turn its output into another run of the performance
source. Performance conclusions use the fifteen performance reports; corrected relay-list
conclusions use `completion-real-relay-list.json`.

Both preliminary `smoke.json` and `smoke-final.json` are retained. Their completion probes used
a generic matching event and are replaced by the corrected relay-list probe. The first smoke
also lacks a lockfile hash; its exact source/build identity is unknown and is not reconstructed.
Executable hashes identify the measured binaries, but ignored build outputs are not committed.

[summary.json](summary.json) is an unchanged numerical rollup of sixteen final processes:
the fifteen performance reports and corrected completion report. It is not another process or
an independent source of measurements. The two preliminary smoke reports are outside that rollup.
There are eighteen raw process reports in total.

## Preservation and interpretation

[SHA256SUMS](SHA256SUMS) records all nineteen JSON artifacts (eighteen process reports plus the
rollup), both retained source snapshots, the manifest and the lockfile. These hashes
were refreshed after the 2026-10-22 terminology edit. Hash paths are
relative to the repository root.

Raw labels such as `coverage.implemented`, `processed_or_applied` and "independent all-input
expected-answer log" retain their original meaning. They do not close the documented coverage gaps:
the oracle repeats source/scope rules; transient inputs are processed without persistence;
current/pending hash-map work omits immutable `Live` snapshots; admission is outside communication
timing; and the ten-ms cache sleep supplies no production backend service measurement.
Separate skipped, unread and received-but-unapplied counts remain in the raw reports.
