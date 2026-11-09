# Recorded executions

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

Raw outputs for this execution are `/tmp/fava-simple-groups-fiatjaf-remote.log` and
`/tmp/fava-simple-groups-f7z-remote.log`. The commands print the complete selected rows, event
IDs, native per-relay feed state and traffic counts. At a terminal their native cards remain
available for inspection.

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
