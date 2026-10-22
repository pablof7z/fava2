# Which source produced which results

Two source versions of this harness have produced results. They are not
interchangeable, and the reason is a rule the first one got wrong.

On 2026-10-22, event terminology was updated in the harness, report keys and prose without
rerunning the experiment. Measurements and recorded source hashes are unchanged. Those hashes
identify the original measured source, before this vocabulary edit.

## `pre-scope-correction/` — commit `3d98866`, before the scope fix

`run-1.json`, `run-2.json` and the three `memory-*.json` files are the
original measurements with updated event labels. They were produced by the
harness at commit `3d98866`, whose `qualifies` admitted **any local
source** to a restricted read:

```rust
known.sources.iter().any(|source| match source {
    Source::Local => true,                          // wrong
    Source::Relay(url) => admitted.contains(url),
}) || known.intended.iter().any(|url| admitted.contains(url))
```

That contradicts the scope contract being evaluated. A restricted read's
admission set holds relay sources only — `fava-subscriptions` builds it
as `admitted_relays().map(Source::Relay)`
(`crates/fava-subscriptions/src/lib.rs:515`), and `docs/specs/scope.md`
gives read admission as on-relay attribution plus retained intent. A
local source reaches a restricted read only through retained intent
naming a relay it admits. The differential test's reference repeated the
same mistake, so it could not catch it.

These files predate the `source` provenance block, so they carry no
hashes. Their provenance is this note plus the commit.

Consequence for every number in them: one ordinary change in ten carried
`Source::Local`, and half the reads were restricted, so those files
over-count deliveries, per-read entries, selected memory and worker
processor time for the restricted half of the read population. They
remain valid as the record of what was run; they are not the corrected
measurement of the proposed contract.

## `corrected-baseline-R1000.json` — after the scope fix

One run of the representative case: 1,000 mixed reads, the stated
workload (50 ordinary changes/sec sustained, a 5,000/sec burst for two
seconds, then quiet), local SQLite cache, 4,096-slot ring. Its own
process, so its resident-size figures are not inherited from an earlier
scenario.

Its `source` block carries the content hash of every file in the
measured path, including the two taken from `fava-events`, and
`settings.scope_rule` states the admission rule in words, so the
artifact says which rule it measured.

The `git_commit` it records is `3d98866` with `git_dirty: true`: the run
was made from the corrected working tree before that tree was committed,
so the commit it names is the *previous* one. The file hashes, not the
commit, identify the sources. They are reproducible with:

```sh
python3 - <<'PY'
import pathlib
def fnv(text):
    value = 0xcbf29ce484222325
    for byte in text.encode():
        value = ((value ^ byte) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"
for path in ["experiments/communication-broadcast/src/main.rs",
             "experiments/communication-broadcast/src/run.rs",
             "experiments/communication-broadcast/src/metrics.rs",
             "crates/fava-events/src/matcher.rs",
             "crates/fava-events/tests/support/workload.rs"]:
    print(fnv(pathlib.Path(path).read_text()), path)
PY
```

Run from the repository root at the commit that follows `3d98866`, this
prints the same five hashes the artifact carries. `provenance.rs` is not
among them: it reports the hashes and is not part of the measured path.

No other scenario was re-run after the correction. Nothing in the
pre-correction files was re-labelled as corrected.
