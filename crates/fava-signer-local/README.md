# fava-signer-local

`LocalSigner` is a secp256k1 private key held in process memory. Generate a key or import one, read
its private-key bytes for storage or display, and sign Nostr events with it: BIP-340 Schnorr
signatures over an event's `id`. It suits an application that intentionally owns its key material.

## Key lifecycle

```rust
# use fava_signer_local::LocalSigner;
# fn example(nsec: &str) -> Result<(), Box<dyn std::error::Error>> {
let generated = LocalSigner::generate();

// Import a decoded nsec, or the bytes `fava_nip49::decrypt(ncryptsec, password)?` returns.
let imported = LocalSigner::try_from(fava_nip19::decode(nsec)?)?;
let from_bytes = LocalSigner::try_from([7u8; 32])?;

// Export for storage or display.
let bytes: [u8; 32] = generated.private_key_bytes();
# Ok(())
# }
```

- `generate()` creates a random key.
- `LocalSigner::try_from([u8; 32])` wraps an existing key and fails when the bytes are not a valid
  secp256k1 private key (all zeros, for example).
- `LocalSigner::try_from(Nip19)` wraps a decoded `nsec` through the same validation; any other
  NIP-19 entity fails.
- The error implements `std::error::Error`, so `?` works in a function or an evcxr cell.
- `private_key_bytes()` returns the key bytes. A `LocalSigner` holds the key in memory only;
  persisting the bytes is the caller's responsibility.

## Signing

`LocalSigner` implements `Signer`, which provides `public_key()`, `signature()` and `sign()`; import
the trait to call them. No runtime is needed to create or hold a signer; `.await` any executor.

```rust
# use fava_event_builder::EventBuilder;
# use fava_signer::{SignError, Signer};
# use fava_signer_local::LocalSigner;
# async fn example(signer: LocalSigner) -> Result<(), SignError> {
let event = signer.sign(EventBuilder::new().kind(1).content("hello")).await?;
assert_eq!(event.pubkey, signer.public_key());
assert_eq!(event.verify(), Ok(()));
# Ok(())
# }
```

- `public_key()` returns the x-only public key derived from the private key.
- `sign(draft)` finalizes an `EventBuilder` (or derives a fresh draft from an `Event` or `&Event`)
  as this signer and returns the signed event.
- `signature(&event)` returns a future that is already complete (a local key is always ready) with
  the BIP-340 signature over `event.id`, for an event whose id and author must stay fixed. The
  event's `pubkey` must equal `public_key()`; an event by another author returns a `SignerError`
  whose message reports a pubkey mismatch. It does not recompute or validate the `id`.
