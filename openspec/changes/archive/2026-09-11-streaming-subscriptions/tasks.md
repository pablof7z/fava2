## 1. Derived live values

- [x] 1.1 Add `Live::fixed`, `map`, `zip` and `Live<Vec<Live<T>>>::all` to `fava-live`: computed on read, memoized by input revisions, `changes()` over all inputs (re-armed for `all`), inputs held until drop; verify tests for an unread value doing no work, one computation per unchanged read, a new inner value in `all` signalling, and dropping releasing inputs.
- [x] 1.2 Add the post-read check that recomputes when a source moved during the read; verify the follows-minus-mutes account-switch test never observes a mixed value, including with the switch made from another thread during reads.

## 2. Cache watches

- [x] 2.1 Split each `Events` commit's visible-set difference into added and removed ids and add `Events::watch(filters) -> Watch` with `current`, `drain` and `changes` (fava-live dependency added), registered under the snapshot lock; verify tests for replacement (new list added, old removed), a late older version reporting nothing, NIP-09 deletion, NIP-40 expiry, `limit` on initial matches only, and no change lost between creation and the first drain, on both memory and redb stores.

## 3. Relay crates

- [x] 3.1 Create `fava-relay` (frames and codec, `Transport`, AUTH policy and signer, event acceptance, the channel transport, one relay's connection) and `fava-relay-pools` (one relay per URL) beside `fava-relays`, which re-exports the shared vocabulary from `fava-relay` so one `Transport` serves both until task 9.1 deletes `fava-relays`; update Cargo, Bazel, `//:all` and `tools/check-build-parity.sh`; verify the workspace builds, `fava-relays` and `fava-transport-websocket` tests still pass, and build parity passes.
- [x] 3.2 Add `NOTICE` and `COUNT` to the inbound and outbound frames, and make `decode` ignore unknown message types; verify tests that a `NOTICE` and a `NEG-MSG` leave the connection and its REQs open.
- [x] 3.3 Add `RelayPool::relay(url) -> Relay` with `url` and `connected`, where every handle and everything made from it holds one claim; verify tests that a handle connects a disconnected relay, a REQ keeps the relay connected after its handle drops, dropping the last user closes the connection, and `connected` goes false on a drop and true on reconnect.
- [x] 3.4 Add `relay.req` and `relay.search` yielding `ReqItem::Event/Eose/Closed` as `Stream`s, each event yielded after it is stored, `auth-required:` handled inside, and a joiner given the matching events already received plus EOSE; verify tests for events-then-EOSE with the events in the cache when yielded, `restricted:` CLOSED ending the stream, auth-required not yielding Closed, a reconnect re-sending the REQ and yielding a new EOSE, a late joiner, and a search result whose content lacks the search text.
- [x] 3.5 Add the difference REQ and the merge after EOSE to the REQ groups; verify the `ids: [A, B]` then `[A, B, C]` test asks the relay only for C and yields A, B, C, EOSE, and a test that fifty successive one-author additions leave at most one wire REQ per filter shape after EOSE, with no repeated events or second EOSE seen by readers.
- [x] 3.6 Add `relay.count` (answer, CLOSED message, resend after a drop, `Err("no answer")` on the reply timeout) and `relay.notices`; verify tests for each count outcome and a notice yielded while REQs stay open.
- [x] 3.7 Add `relay.send` settling only on `OK` with the relay's message, writing again after a drop, overflow or reply timeout, and refusing with the relay's message when AUTH can't be done; verify tests for drop-after-write then reconnect, timeout then answer, `blocked: spam`, and AUTH declined / signing failed / AUTH rejected.
- [x] 3.8 Add `relay.nip11()` from one pool-owned document per URL, fetched on first ask and after each new connection, holding no connection claim; verify tests for present, missing and failed documents, a key change seen after a reconnect, and no connection opened by holding only the document.

## 4. Subscriptions

- [x] 4.1 Add `LiveFilter`, `Request` (`from`, `only_from`), `Match`, `Item`, `Results`, `RelayReply` and `Subscription` (`next`, `live`, `flat_map`) beside the existing executor, with `sync` over a cache watch and the live inputs; refuse filters with search text; verify tests for cached-first then new events, one yield per event across relays, replacement yielding new then removal, a live `authors` addition and removal, an empty live set matching nothing, `flat_map` counting contributions, and the search refusal.
- [x] 4.2 Add the subscription task: route the concrete request, open `Req`s for route plus `from` relays (or only `only_from` relays), open new before dropping old on a change, record per-relay EOSE and CLOSED, and yield a relay's EOSE after its earlier events; verify tests for Dave's write relay being added and an unused relay's REQ closed after the new REQs opened, per-relay EOSE resetting on a change, `only_from` asking no router, and dropping the subscription closing its REQs.

## 5. Publications

- [x] 5.1 Set `created_at` at publish when the input has none and persist it; add `Publications::unsigned()` keeping each entry until Events accepted the signed event or signing failed; verify tests that the unsigned id equals the signed id, and that a restart signs the same event.
- [x] 5.2 Apply the unsigned overlay in subscription `sync` (signed wins on the same id, a winning unsigned replaceable hides the stored one, deletions wait for storage) and run the unsigned matcher and `Filter::match_event` over the same events; verify tests for the offline note becoming signed with no removal between, the offline contact list hiding the stored one, a signing failure yielding removal and restoring the hidden version, and matcher agreement.
- [x] 5.3 Send deliveries through `pool.relay(url).send(event)`, recording `Accepted` or `Refused` and no longer producing `Stopped`; verify `tools/cargow nextest run -p fava-publications -p fava-publications-redb` including a drop-after-write delivery staying `Waiting` until the relay answers.

## 6. Routers

- [x] 6.1 Move Outbox to `fava.events().watch([kind 10002])`, applying `Added`/`Removed` to its LRU, with indexer lookups as `relay.req` held by the route work; move relay hints to a watch on the referenced ids; verify `tools/cargow nextest run -p fava-router-outbox -p fava-router-hints -p fava-router-fallback -p fava-routing`.

## 7. Protocol crates

- [x] 7.1 Rewrite `fava-follows::follows(fava, authors) -> Live<BTreeSet<PublicKey>>` over a subscription, keeping `followed_keys`, `follow` and `unfollow`; verify tests that following and unfollowing change the set, including while offline through an unsigned list.
- [x] 7.2 Rewrite `fava-simple-groups` `saved_by`, `events_in` and `state_of` as in design decision 9 and add the `fava` dependency; move `fava`'s tests that use simple-groups into `crates/fava/tests/`; verify the key-change test, a group-id collision across two hosts in `state_of` keeping each host's state apart, and `tools/cargow nextest run -p fava-simple-groups -p fava`.

## 8. fava and examples

- [x] 8.1 Make `Fava::subscribe` take `impl Into<Request>`, add `fava.relays()`, build the pool in construction, remove `relay_read`, `relay_send`, `relay_document` and `subscriptions()`, and point `fava-transport-websocket` at `fava-relay`; verify `tools/cargow nextest run -p fava -p fava-transport-websocket`.
- [x] 8.2 Migrate `events-lifecycle`, `publication-progress`, `publish-as-account`, `relay-auth`, `relay-query-routing-explorer` and `replaceable-update`, using `relay.req` where an example checks what one relay sent; verify each builds and its Bazel E2E target passes.
- [x] 8.3 Migrate `reactive-feed` and `simple-groups` to the live-value chain (`accounts → follows → saved_by → state_of`); verify their Bazel E2E targets pass, including the account switch in `reactive-feed`.

## 9. Removal

- [x] 9.1 Delete `fava-queries`, move `RoutedRead` into `fava-routing`, delete the old subscription executor and the `Relays` URL-taking API with its phase/attempt/history types (the whole `fava-relays` crate), move the new subscription API to the root of `fava-subscriptions`, and remove Publications' unused pending projection; update Cargo, Bazel and `//:all`; verify `git grep -nwE 'fava_queries|fava-queries|RelayReadPhase|RelayReadEnd|RelaySendEnd|RelayDocumentState|SourceRecord|InitialResponse|PendingProjection|relay_read|relay_send|relay_document' -- crates examples` and `git grep -n 'Query<' -- crates examples` return nothing (whole words, so fixture helpers like `read_relay_ready` do not match) and the workspace builds.

## 10. Docs and other plans

- [x] 10.1 Update `docs/architecture/API.md`, `README.md`, `authentication.md`, `events.md`, `local-first.md`, `nip29.md`, `persistence.md`, `publications.md`, `relays.md`, `resource-demand.md`, `routing.md` and `subscriptions.md`, delete `queries.md`, update crate READMEs and create the `fava-live`, `fava-relay` and `fava-relay-pools` READMEs; verify the whole-word grep from 9.1 plus `fava_relays|fava-relays` over `docs`, crate READMEs and `README.md` returns nothing, excluding `docs/architecture/issues` and `docs/architecture/resource-demand-plan.md` (historical records; the plan carries a note pointing here).
- [x] 10.2 Mark `openspec/changes/unify-query-routing-lifecycle` superseded in its proposal; verify `openspec validate --all` passes.

## 11. Verification

- [x] 11.1 Run the gates in `docs/testing.md` on one source revision (workspace nextest with fixtures, doctests, fmt, clippy, build parity, Bazel `//:all`) and record the revision and results in `verification.md`.
