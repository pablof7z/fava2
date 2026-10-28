# fava2 consumer API, by example

the apps below are runnable examples of the current public fava APIs. each app's README describes its scenarios and run instructions. automated Cargo and Bazel tests execute the same apps.

the shared [fixture instructions](../crates/e2e-support/live/README.md) describe the isolated relay profiles and required executable inputs. fixtures are prepared before tests, not downloaded or built by test bodies.

## implemented proofs

| Directory | What the app does |
| --- | --- |
| [`account/`](account/) | generates keys, attaches signers, switches accounts, signs with `Scoped::sign`, publishes the signed event object, reads them on a named relay, and keeps one live author query through an account switch. |
| [`relay-query-routing-explorer/`](relay-query-routing-explorer/) | the reading REPL: a relay's NIP-11 document and what it sends, a live query whose authors change with a follow list and a settable key, and a read the routers send to relays (fava-router-outbox, then fava-router-fallback), plus scopes and subscriptions as values (`Scope::new()`, `subscribe`, `wait!`, `drop`: backfill, live arrival, EOSE, exclusive-relay admission, NIP-09 deletion, `limit`), and the relay pool's state (`$fava.relays().relays()`: held relays, their REQs, holders and EOSE), written as fava calls and driven by four checked-in scripts. At a terminal the pool and each relay are drawn as live cards. |
| [`publication-progress/`](publication-progress/) | publishes to fixed relays or through routing and explicitly reads the saved publication record: targets, exact answers, routing state and stopped fact. Its script waits for each publication to end with `wait!` and checks the accepted and refused answers. At a terminal a live publication is drawn as a card you can stop or retry from the keyboard. |
| [`event-builder/`](event-builder/) | the event REPL: build, edit, sign, validate and inspect several events with several accounts by assignment, and see that editing a signed event leaves its id and signature as they were. It needs no relay; its checked scripts are verified with `Event::verify`. |
| [`nip19/`](nip19/) | the NIP-19 REPL: encode keys, ids and events (`encode`, `Nip19::encode_event`, which picks `nevent` or `naddr`, and `Nip19::encode_pubkey`, which picks `npub` or `nprofile`) and decode any of the seven formats, written as `fava-nip19` calls. It needs no relay; its checked scripts are read back with `fava-nip19`. |
| [`replaceable-update/`](replaceable-update/) | the follow-list REPL: build an edit from the list shown (`follow`, `unfollow`), publish the complete event later, and accept optimistic races without hidden rebasing, driven by a checked-in script. |

NIP-29 groups, interactive AUTH and the group-dependent composed feed remain desired product
capabilities. Their implementations are absent, so this directory contains no executable shell
claiming to demonstrate them. The requirements remain in [the owning specs](../../docs/specs/e2e-apps.md).
