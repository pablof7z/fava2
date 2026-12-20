# Fava2 consumer feedback: NIP-29 group discovery EOSE, publish verdict awaiting, and key parsing

## Consumer task and intended workflow

Spiti+ (`~/Work/household`, branch `mosaico-fava2-nip29`) is migrating its compiled Mosaico plugin (`plugins/mosaico/rust`) from local Unix socket IPC (`~/.mosaico/daemon.sock`) to direct NIP-29 communication over WebSocket using Fava2 so the plugin works identically on iPhone, iPad, Mac Catalyst, and daemon.

The plugin's core consumer workflows against a single configured NIP-29 relay (e.g. `wss://nip29.f7z.io`) are:

1. **Cold-start channel listing**: connect to the configured NIP-29 relay, discover all NIP-29 groups (`kind:39000`), wait until initial relay backfill (`EOSE`) settles, and return the deduplicated `SimpleGroupMetadata` list.
2. **User-initiated write-back (`send_to_session` / `dispatch_agent`)**: sign a `kind:9` draft with the operator's `LocalSigner` (loaded from Keychain / local config as `nsec1...` or 64-char hex), publish it to a `SimpleGroup`, and await the relay's `OK` / refusal verdict (or timeout) to report success or failure to the UI.

## Fava2 revision and relevant APIs / call sites

- **Fava2 revision**: `f632d5c9` (`master` at `https://github.com/pablof7z/fava2.git`)
- **Language binding**: Rust crates (`fava`, `fava-simple-groups`, `fava-signer-local`, `fava-nip19`, `fava-transport-websocket`)
- **Consumer call sites**:
  - `plugins/mosaico/rust/src/client.rs` (`start_synced_sub`, `fetch_group_metadata`, `publish_group_event`)
  - `plugins/mosaico/rust/src/signer.rs` (`parse_local_signer`)

## Observed limitations

### 1. `simple_groups_on(&fava, relay)` cannot signal initial EOSE / backfill completion

`fava_simple_groups::simple_groups_on(&fava, relay)` (`crates/fava-simple-groups/src/reads.rs#L179-L186`) returns `LiveQuery<(PublicKey, SimpleGroupMetadata)>`. Calling `.start()` returns `ValueSubscription<(PublicKey, SimpleGroupMetadata)>` (`crates/fava/src/live_query.rs#L468-L508`), which exposes only `live()`, `requests()`, `close()`, and `stop()` — there is no `backfill()`, `close_on_eose()`, or `on_eose(...)`.

```rust
let groups = fava_simple_groups::simple_groups_on(&fava, relay).start();
// Cannot await EOSE or check Backfill::Complete before reading:
let snapshot = groups.live().snapshot(); // empty on cold start before relay replies
```

Because `ValueSubscription` cannot distinguish "initial backfill still in flight" from "relay has zero groups", the plugin had to bypass `simple_groups_on` and hand-roll:
- a raw `fava.subscribe(Filter::new().kinds(KIND_SIMPLE_GROUP_METADATA))` with `.on_eose(...)` driving an `AtomicBool` + `tokio::sync::Notify`,
- manual `SimpleGroupMetadata::from_event(&ev)` decoding, and
- manual `latest_by_id` deduplication by `created_at`.

### 2. No async helper to await a `PublishBuilder` / `SimpleGroup::publish` relay verdict

`SimpleGroup::publish(&fava, draft).start()` (`crates/fava/src/lib.rs#L630-L640`) returns only a `PublicationId`. To await acceptance or refusal for a single-relay write-back action, the consumer must write a ~40-line loop over `fava.publication(pub_id)` inspecting `signing_error`, `record.answers`, `record.gave_up`, and `tokio::time::timeout(..., state_live.changed())`:

```rust
let pub_id = group
    .publish(&fava, draft)
    .with_session(Session::Signer(Arc::new(signer)))
    .start()?;
let mut state = fava.publication(pub_id).unwrap();
loop {
    let snap = state.snapshot();
    if let Some(err) = &snap.signing_error { /* ... */ }
    if let Some(answer) = snap.record.answers.get(&relay) { /* Accepted / Refused */ }
    if snap.record.gave_up.contains(&relay) { /* ... */ }
    state.changed().await;
}
```

### 3. `fava-signer-local` requires manual hex decoding and `nsec` dispatch

`LocalSigner` (`crates/fava-signer-local/src/lib.rs#L78-L97`) implements `TryFrom<[u8; 32]>` and `TryFrom<Nip19>`, but has no `parse(&str)` / `FromStr` accepting either `nsec1...` or 64-char hex. Every consumer that accepts a user-supplied secret key has to implement its own hex parser + `fava_nip19::decode` branch.

## Comparison with other Nostr libraries (source-verified)

- **EOSE-bounded relay fetch (`nostr-sdk` `0.45.2`)**: `Client::fetch_events` (`nostr-sdk-0.45.2/src/client/mod.rs:963`) and `Relay::fetch_events` (`nostr-sdk-0.45.2/src/relay/mod.rs:407`) fetch matching events from a relay and resolve once EOSE or the configured timeout is reached.
- **Secret key parsing (`nostr` `0.45.4`)**: `Keys::parse(secret_key: &str)` (`nostr-0.45.4/src/key/mod.rs:118`) and `SecretKey::parse(secret_key: &str)` (`nostr-0.45.4/src/key/secret_key.rs:57`) accept both `nsec1...` Bech32 and 64-char hex in a single call.
- **Publish verdict awaiting (`nostr-sdk`)**: `Client::send_event_builder` / `Relay::send_event` awaits relay `OK` and returns a structured delivery outcome (`Output<EventId>` / `Relay` error) without a manual state-machine loop.

## What Fava2 needs to provide

1. **EOSE / backfill readiness on `ValueSubscription` (and `LiveQuery`)**: expose `backfill()` / `on_eose` (or a `wait_for_eose(timeout)` helper) on `ValueSubscription` so `simple_groups_on(&fava, relay)` can be used directly on cold start without dropping down to raw `Filter::new().kinds(39000)`.
2. **Async publish completion helper on `Fava` / `PublishBuilder`**: e.g. `publish(...).await_result(timeout)` or `PublicationHandle::wait(timeout)` that resolves once signing fails or all target relays answer/give up.
3. **`LocalSigner::parse(&str)` (or `FromStr`)**: parse both `nsec1...` and 64-char hex secret keys in `fava-signer-local`.

Once (1)–(3) land in Fava2 `master`, `plugins/mosaico/rust` can delete its `SyncedSubscription` EOSE wrapper, its `fetch_group_metadata` raw-filter workaround, its 40-line `publish_group_event` loop, and its manual hex key parser, and re-verify against both `MockTransport` and `wss://nip29.f7z.io`.
