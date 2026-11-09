# Recorded executions

## Bounded CPU verification

On 2026-11-09, the normal `tools/fava-repl` launcher was exercised after integrating the
relay runfiles launcher and session exit hooks. Its default optimized build was verified from
the actual running `fava-repl-bin` executable. Both read-only public views used a fresh memory
cache and a 120×55 terminal with the group list and feed expanded. Measurement started after
at least ten seconds of startup and confirmation that both cards had data; no compiler was
running concurrently.

| Public view | Groups / contributing people | Feed events | CPU during each five-second interval |
| --- | --- | --- | --- |
| `_@fiatjaf.com` | 133 / 30 | 1656 | 18.0%, 17.6% |
| `_@f7z.io` | 222 / 98 | 1464 | 29.0% |

CPU is the change in process user-plus-system CPU time divided by measured monotonic wall
time; 100% means one core. These are short loaded-scene measurements, not an idle-use claim.
The original runaway process was observed at 287.6% using `ps`'s CPU estimate, a different
measurement method. Relay availability and discovered data vary between runs. The f7z capture
also showed 190 newly arrived feed events awaiting the existing `n` action.

The final commands were the README's normal launcher commands with each public `view_as`
key. The bounded harness is `/tmp/fava-cpu-integrated-proof.py`; exact commands, executable,
CPU and wall-time deltas, data counts and cleanup results are in
`/tmp/fava-cpu-integrated-fiatjaf.json` and `/tmp/fava-cpu-integrated-f7z.json`.
Readable captures use the corresponding `-before.txt` and `-after.txt` names. Both measured
processes (26903 and 27864) were terminated and independently verified gone. The preliminary
launcher-path detection attempt also exited with its process gone before either measurement.

The affected native, group, feed, observation, REPL, terminal, command and script targets all
passed: 14 Bazel targets, including 34 `fava-live`, 73 `fava`, 48 `fava-feed`, 22
`fava-simple-groups` and 151 REPL unit tests. `fava-observations` passed 46 tests with its three
existing ignored tests. Strict Clippy covered the actual Rust `fava-repl-bin`, its tests and the
changed `fava-live`/`fava` libraries and tests. Rust formatting and launcher shell syntax passed.
Copied test logs are in `/tmp/fava-cpu-final-checks/`.

## Live group-list presentation

Executed the current README commands in terminal sessions on 2026-11-09 with fresh memory
caches and real WebSocket transports. The cards opened before data arrived, without printing
the selected group rows or feed events as JSON. The fiatjaf view showed 133 distinct group
handles and 30 contributing people; the f7z view showed 222 handles and 98 people in the
captured frames. These are observations, not fixed expected counts.

The native terminal at 140×65 displayed both feed event previews and the group list. After
resizing the fiatjaf session to 80×24, the group card showed three groups per page. Selecting
its chip and pressing PgDn moved from groups 1–3 to 4–6; End reached groups 131–133. Its
visible rows included:

```text
GROUPS   Groups of followed people                     133 groups · 30 people
Requests: 150/253 EOSE · 61 pending · 42 closed · 5 offline hosts

Alchemy                                                             2 follows
3bebe4491ff4692185d04095a7bb3210 @ spatia-arcana.com
Follows: 4abc8f17…72470848, c230edd3…8ad4a712
Alleycats                                                           2 follows
stuthablou @ pyramid.fiatjaf.com
Follows: 3f11abb2…32a42f40, 7fa56f5d…751ac194
```

The final page retained groups without metadata. Authentic relay problems appeared as readable
`auth-required` CLOSED messages and connection failures, alongside the live request counts.
The f7z view was also inspected at 100×36 with the same group and feed cards.

Bounded native terminal captures from this run:
`/tmp/fava-simple-groups-widget-fiatjaf-140x65.txt`,
`/tmp/fava-simple-groups-widget-fiatjaf-80x24-first.txt`,
`/tmp/fava-simple-groups-widget-fiatjaf-80x24-next.txt`,
`/tmp/fava-simple-groups-widget-fiatjaf-80x24-last.txt` and
`/tmp/fava-simple-groups-widget-f7z-100x36.txt`.

The focused rendering and lifetime checks passed alongside all 141 REPL unit tests and both
ordinary-WebSocket group showcase scenarios. The captured-event scenarios also draw the
group-list widget from the same retained native operation and check readable handles, hosts
and contributing people. Strict REPL Clippy and formatting of the affected Rust files passed.

Executed on 2026-11-09 from the repository root. These are observations at the time each script
printed its snapshot; they do not claim complete network history or complete public membership.

## Remote read-only runs

Both exact commands in [README](README.md) exited successfully. Each created a fresh memory
cache and a real WebSocket transport, with no signer or login. Lists and feeds therefore came
from incoming public relay events. No events were published.

| Public view | Snapshot time (UTC) | Attributed list rows | Feed events | Traffic frames: indexer / basspistol / pyramid |
| --- | --- | --- | --- | --- |
| `_@fiatjaf.com` | 16:58:29 | 11 | 49 | 26 / 111 / 55 |
| `_@f7z.io` | 16:58:41 | 5 | 57 | 4 / 91 / 46 |

The fiatjaf view included Setto's `goostublargh` handle at `wss://basspistol.org`, with metadata
name “𝕸𝖎𝖝 𝕿𝖆𝖕𝖊”. The f7z view included fiatjaf's `oycleloughr` handle at
`wss://pyramid.fiatjaf.com`, with metadata name `nak`. Both list snapshots also retained rows
whose metadata was still null.

The fiatjaf feed's first printed event was
`ed348856693ed3095353b267598d17056e65630e62c312796f6525f4ee745a85` (`h1`). The f7z feed's
first printed event was
`2829fd1c553e32b19904b781c6cfe41f385c287fb7ba370679dd92a9e0ca7df1` (`goostublargh`).
These merged feed snapshots include the OR of saved, administered and membered groups;
their first event need not belong to the first displayed list row.

Raw outputs for this earlier snapshot execution are `/tmp/fava-simple-groups-fiatjaf-remote.log`
and `/tmp/fava-simple-groups-f7z-remote.log`. Those runs preceded the live group-list
presentation. The current showcase opens the group and feed cards immediately at a terminal;
the historical redirected JSON captures establish data arrival, not the current terminal UI.

## Original-event replay

The two `bindings::fava_simple_groups::replay` scenarios execute the same bundled selection
command in the real evaluator. Native `MockTransport` serves the fourteen signed captures at
their original source URL keys. This is deterministic captured-data proof, separate from the
remote observations above.

The fiatjaf view asserts Setto → `goostublargh` at `wss://basspistol.org` and original post
`30d1eeeeac6d2b3e672842d028212e7a0a6e5ad76e88c2c3db6b5096a4376605`. The f7z view asserts
fiatjaf → `oycleloughr` at `wss://pyramid.fiatjaf.com` and original post
`ae14759ca862bcebf10019d962a02c46e99ebb39632de08b17b9352e1e580a82`.
Each also reads actual administrator, member and discovered metadata state through the native
query bindings, retains rows without metadata, and asserts that no EVENT was published.

The original twelve capture files were copied byte for byte. Both additional original events
passed `nak verify`. Native ingest validates the replayed signed events through its usual path.
The existing ordinary-WebSocket content and management/List showcases remain separate proofs
of native publication acceptance/readback, multi-group publication and private-list encryption.

## Native current-account input

The focused `absent_view_input_uses_live_current_account_across_login_logout_and_switch`
scenario starts the bundled command with `$view_as` unbound and no logged-in account. Its
default stores `$fava.current_pubkey()` as the native `Live<Option<PublicKey>>`. The same list
and feed then select the first synthetic owned actor's followed person's group/content after
login, clear on logout and select the second actor's different group/content after login.
The assertion inspects the retained typed live input as well as exact person, handle and
content values. All fixture events are signed by their own synthetic actors; the client writes
no events. The focused scenario passed with 136 unrelated unit tests filtered out.
