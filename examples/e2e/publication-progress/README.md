# Publication progress

This runnable app executes full local-relay scenarios through `Fava`:

- a fixed publication gets exact `Accepted` and `Refused` outcomes, the refusal keeping the relay's message, becomes terminal, and does not report all destinations accepted;
- a relay that drops the connection after the `EVENT`, without `OK`, remains absent from the answer map and the publication is not terminal: only a factual relay answer settles that destination. The app watches `fava.relays().relay(url).connected()`; two connections ending within 1.5 s show the event was written again on the second, because the endpoint ends a connection early only after reading an `EVENT`;
- a fixture receipt side channel first witnesses the intended exact `EVENT` at the silent relay; only then does the app observe that relay remaining unanswered for 750 ms, an observer deadline rather than publication completion;
- a fixed publish with no relay is refused before admission with
  `PublishError::NoDeliveryPath` and leaves the publications snapshot unchanged;
- one routed publication gets the same exact accepted/refused outcomes but never becomes terminal;
- the retained `Route` is read with `Route::snapshot` and observed with `Route::live`. The router follows one scoped `fava.subscribe(Request::new(..))` for the controller's control events, with `on_relays` asking only the indexer, through `Subscription::flat_map` into a live set of named relays. Publishing a control event expands that same route, and the original event is delivered to the later destination;
- an explicitly labelled `PublicationStore` boundary wrapper refuses one post-admission commit before delegating to a real isolated `RedbPublicationStore`; the publication-local wait closes, a later publish returns `PublishError::Failed` with the store's failure, neither terminal predicate changes, the failed owner and storage are dropped, and a new owner is reconstructed from reopened Redb storage.

The package is `fava2-publication-progress`. Its Bazel targets are `//examples/e2e/publication-progress:publication-progress`, `//examples/e2e/publication-progress:test`, and `//examples/e2e/publication-progress:e2e`. The `:test` regression destroys the final wrapper on one runtime worker, waits for the close edge on another, and immediately reopens Redb, proving the notification follows durable-store destruction without sleeps or polling. `tests/e2e.rs`, `tests/bazel_e2e.rs`, and `run.sh` select the shared `publication-progress` profile and use `run-supervised.py` directly. The Bazel test declares `//:nostr-rs-relay` as a runfile and passes its resolved path as `FAVA_E2E_ORDINARY_RELAY_BIN`; Cargo and `run.sh` require that variable from their caller. Root aggregation and the shared profile implementation are intentionally owned elsewhere.

Run with the root-supplied ordinary relay:

```sh
FAVA_E2E_ORDINARY_RELAY_BIN=/path/to/nostr-rs-relay \
  examples/e2e/publication-progress/run.sh
FAVA_E2E_ORDINARY_RELAY_BIN=/path/to/nostr-rs-relay \
  cargo test -p fava2-publication-progress --test e2e
bazel test //examples/e2e/publication-progress:e2e
```

The shared launcher profile supplies:

```text
FAVA_E2E_ACCEPT_URL
FAVA_E2E_REFUSE_URL
FAVA_E2E_SILENCE_URL
FAVA_E2E_SILENCE_RECEIPT_SOCKET
FAVA_E2E_FAILURE_URL
FAVA_E2E_INDEXER_URL
FAVA_E2E_LATER_URL
FAVA_E2E_STORE_FAILURE_URL
FAVA_E2E_PUBLICATION_STORE_PATH
```

All URLs must be disposable loopback WebSocket endpoints. The accept relay must return matching `OK true` responses for the fixed and routed events. The refuse relay must return matching `OK false` responses for every event it receives. The silence relay must complete the handshake, consume its intended `EVENT`, emit no relay response, and remain connected beyond 750 ms. The profile must expose a ready Unix stream at `FAVA_E2E_SILENCE_RECEIPT_SOCKET`; after receiving that exact `EVENT`, it writes the event's 64-character lowercase hexadecimal id plus newline to the side channel. This is positive fixture observation only, never a relay `OK`, acceptance, or Publications transition. The app verifies the id and starts its 750 ms public unanswered observation afterward. The failure relay must accept every connection, complete the handshake, consume one `EVENT`, then close without `OK`, and close a connection that sends no `EVENT` only after two seconds; an HTTP 503 connect refusal is not equivalent. The indexer must return `OK true` for the control event. The later relay must return `OK true` for the original routed event.

`FAVA_E2E_PUBLICATION_STORE_PATH` must be a fresh path for one isolated Redb file. The app builds its `Publications` owner over the wrapper before assembling `Fava`, so the owner has no relays yet, and admits one signed event for the store-failure and refuse relays. Once both destinations are durably unanswered, it arms its one explicit boundary refusal and flushes

```text
store injection=refuse-one-post-admission-commit armed=true
publication-progress store-failure-ready publication=… event=…
```

Only then does it assemble `Fava`, which gives the owner its relays and starts both sends. The store-failure relay must complete the handshake, consume its `EVENT` without answering, and close only after both the marker and `EVENT` have arrived, in either order; it never answers, so it stays absent from the answer map. The refuse relay's `OK false` is the next commit: recording `Refused` receives `StoreCommit::Aborted` without calling Redb or claiming persistence, and the owner fails. The last acknowledged durable state, both destinations unanswered, therefore remains in the isolated file. The app observes complete old-storage release, reopens that file with `RedbPublicationStore::open`, and constructs a new owner that still shows both destinations absent from the answer map. This is labelled fault injection at the public store boundary, not a production fault API, synthesized Publications state, queued `MemoryPublicationStore` outcome, automatic healing, or resumed delivery.

No route settlement or elapsed deadline closes a routed publication, and the app defines no completion threshold.

historical failures are retained in [`RUN-E2E-1.log`](RUN-E2E-1.log) and [`RUN-E2E-2.log`](RUN-E2E-2.log). the first exposed the post-handshake-close defect; the second reached the store barrier and failed because the marker did not recognize hexadecimal publication IDs. both defects were subsequently corrected. the current fixture matches `publication=[0-9a-f]{32}`. both logs predate the relay API in which a dropped connection leaves the destination unanswered until the relay answers. neither historical log is a successful full run; use the automated commands above to verify the current implementation.
