# fava-signer-local

`LocalSigner` is a secp256k1 private key held in process memory. Generate a key or import one, read
its private-key bytes for storage or display, and sign Nostr events with it: BIP-340 Schnorr
signatures over an event's `id`. It suits an application that intentionally owns its key material.

## Key lifecycle

```rust
# use fava_signer_local::LocalSigner;
# let saved_bytes = [7u8; 32];
let generated = LocalSigner::generate();

// Import 32 decoded private-key bytes.
let imported = LocalSigner::from_private_key_bytes(saved_bytes)
    .expect("saved bytes are a valid private key");

// Export for storage or display.
let bytes: [u8; 32] = generated.private_key_bytes();
```

- `generate()` creates a random key.
- `from_private_key_bytes([u8; 32])` wraps an existing key and returns `None` when the bytes are not
  a valid secp256k1 private key (all zeros, for example).
- `private_key_bytes()` returns the key bytes. A `LocalSigner` holds the key in memory only;
  persisting the bytes is the caller's responsibility.

## Signing

`LocalSigner` implements `Signer`, which provides `public_key()` and `sign()`; import the trait to
call them.

```rust
# use fava_signer::{Signer, SignerError};
# use fava_primitives::Event;
# use fava_signer_local::LocalSigner;
# async fn example(signer: LocalSigner, event: Event) -> Result<(), SignerError> {
assert_eq!(event.pubkey, signer.public_key());

let signature = signer.sign(&event).await?;
println!("{}", signature.to_hex());
# Ok(())
# }
```

- `public_key()` returns the x-only public key derived from the private key.
- `sign(&event)` returns a future that is already complete (a local key is always ready) with the
  BIP-340 signature over `event.id`.
- The event's `pubkey` must equal `public_key()`. An event by another author returns a
  `SignerError` whose message reports a pubkey mismatch.
- The signature is made over the `id` the event carries; `sign` does not recompute or validate it,
  so the `id` must already be finalized.
