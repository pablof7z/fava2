# Scope per-publish ephemeral signers in fava-publications and allow signed group events in fava-simple-groups

## Consumer workflow

TTS29 (`~/Work/tts29`) runs a long-lived producer daemon (`tts29d`) whose own daemon key administers the NIP-29 group (`9007`, `9000`), uploads Blossom artifacts (`24242`), and stays logged in for the process lifetime.

Individual local publish requests may supply a one-shot `AGENT_NSEC` so that a single spoken item (or spoken tree) is signed as that calling agent without changing the daemon's active identity, persisting the secret to disk or journals, or retaining the agent's private key in memory after the request finishes ([`daemon/src/identity.rs`](../../tts29/daemon/src/identity.rs#L19-L86), [`docs/daemon-production.md`](../../tts29/docs/daemon-production.md#L83-L89)).

## Current behavior

At Fava2 commit `1735fbfec7fd43cf167f74e9195f2963bdf9c835`, both paths for publishing a NIP-29 group event with an ephemeral signer have a limitation:

1. **Passing the ephemeral signer via `.with_session(ephemeral_signer)` leaks the signer permanently in memory**:
   In [`crates/fava-publications/src/lib.rs`](../crates/fava-publications/src/lib.rs#L766-L772), `FavaPublications::publish` inserts `scope.signer()` unconditionally into `Inner.bound_signers: Mutex<BTreeMap<PublicKey, Arc<dyn Signer>>>` ([`line 433`](../crates/fava-publications/src/lib.rs#L433)):

   ```rust
   let ephemeral = Arc::new(LocalSigner::try_from(nsec)?);
   let id = group
       .publish(&fava, draft)
       .with_session(ephemeral)
       .start()?;
   // Even after `id` reaches `is_terminal()` or `fava.stop_publication(id)` is called,
   // `Inner.bound_signers` still holds `Arc<dyn Signer>` (the secp256k1 Keypair) forever.
   ```

   No code path in `fava-publications` removes entries from `bound_signers` on delivery completion, `stop()`, or via an explicit unbind method. A long-running daemon serving requests from distinct ephemeral agents accumulates private key material in `bound_signers` indefinitely, violating TTS29's request-signer cleanup invariant (`request_signer_is_removed_by_its_exact_nmp_registration` in [`daemon/src/identity.rs`](../../tts29/daemon/src/identity.rs#L100-L113)).

2. **Pre-signing externally cannot use `SimpleGroup::publish`**:
   [`SimpleGroupPublish::publish`](../crates/fava-simple-groups/src/lib.rs#L178-L186) accepts only `impl Into<EventBuilder>`, not `impl Into<Publishable>`:

   ```rust
   let signed: Event = ephemeral_signer.sign(draft).await?;
   // `From<Event> for EventBuilder` (crates/fava-event-builder/src/lib.rs#L290-L307)
   // strips `id`, `pubkey`, `created_at`, and `sig`, causing `group.publish` to re-sign
   // as the daemon's logged-in session instead of publishing the signed event.
   group.publish(&fava, signed).start()?;
   ```

   Bypassing `SimpleGroup::publish` to call `fava.publish(signed).only_on_relays(group.relays().iter().cloned())` forces the consumer to hand-assemble the NIP-29 `h` tag and group relay routing outside `fava-simple-groups`, and still provides no way to scope an ephemeral signer to one publication if the relay requires NIP-42 AUTH as that signer.

## Reproduction

1. Construct a `Fava` instance with a logged-in daemon `LocalSigner`.
2. Create an `ephemeral = Arc::new(LocalSigner::generate())` and keep a `Weak<LocalSigner>` (via `Arc::downgrade(&ephemeral)`).
3. Publish a draft with `group.publish(&fava, draft).with_session(ephemeral as Arc<dyn Signer>).start()?` and drop the caller's `Arc`.
4. Wait until the relay returns `OK true` (`record.is_terminal() == true`), or call `fava.stop_publication(id)`.
5. Observe `weak.strong_count() > 0`: `FavaPublications`'s `Inner.bound_signers` still retains the ephemeral `LocalSigner` until the entire `Fava` instance is dropped.

## Comparable consumer API

- **NDK** ([`core/src/events/index.ts#L490-L560`](https://github.com/nostr-dev-kit/ndk/blob/master/core/src/events/index.ts#L490-L560)): `await event.sign(ephemeralSigner)` followed by `await event.publish(relaySet)` signs the event with the one-off signer and publishes the signed event without registering or retaining `ephemeralSigner` on the long-lived `NDK` instance.
- **rust-nostr (`nostr-sdk`)** ([`EventBuilder::sign_with_keys`](https://docs.rs/nostr/latest/nostr/event/builder/struct.EventBuilder.html) + [`Client::send_event_to`](https://docs.rs/nostr-sdk/latest/nostr_sdk/client/struct.Client.html)): signs a single event with ephemeral `Keys` and sends it to target relays without storing those keys inside `Client`.

## Resolution and verification

1. In `fava-publications`, keep per-publish `.with_session(signer)` signers scoped to that publication's active delivery (stored in the per-publication `signers` map and removed in `finish_delivery` / `stop`, rather than inserted permanently into `bound_signers`, which should track only explicitly bound long-lived accounts from `log_in` / `bind_signer` — or provide explicit unbinding/reference-counted release).
2. Optionally, also allow `SimpleGroupPublish::publish` to accept `impl Into<Publishable>` (verifying the `h` tag on already-signed `Event`s) so pre-signed group events can still flow through `SimpleGroup::publish`.

Verify with the `Weak<LocalSigner>` reproduction above that `weak.strong_count() == 0` once a `.with_session(ephemeral_signer)` publication completes or is stopped, while a `fava.log_in(daemon_signer)` signer remains bound across publications and NIP-42 AUTH continues to work during delivery.

TTS29's migration of ephemeral per-request `AGENT_NSEC` publication cleanup in `daemon/src/identity.rs` and `daemon/src/production.rs` is blocked on this gap.
