# fava-signer-local

`LocalSigner` is a secp256k1 private key held in process memory. Generate a key or import one, read
its private-key bytes for storage or display, and sign Nostr events with it: BIP-340 Schnorr
signatures over an event's `id`. It suits an application that intentionally owns its key material.

## Key lifecycle

```rust
# use fava_signer_local::LocalSigner;
# fn example(nsec: &str) -> Result<(), Box<dyn std::error::Error>> {
let generated = LocalSigner::generate();

// Import a decoded nsec, or 32 private-key bytes from any source.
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
- Both fail with `fava_signer_local::Error`, a `std::error::Error`, so `?` works.
- `private_key_bytes()` returns the key bytes. A `LocalSigner` holds the key in memory only;
  persisting the bytes is the caller's responsibility.

## Signing

`LocalSigner` implements `Signer`; import the trait to call `public_key()`, `sign()` and
`signature()`. Creating and holding a signer needs no async runtime, and a signing future completes
on its first poll, so any executor can drive it.

```rust
# use fava_primitives::Event;
# use fava_signer::{SignError, Signer};
# use fava_signer_local::LocalSigner;
# async fn example(signer: LocalSigner, event: Event) -> Result<(), SignError> {
let signed = signer.sign(event).await?;
println!("{} signed by {}", signed.id, signer.public_key());
# Ok(())
# }
```

- `public_key()` returns the x-only public key derived from the private key.
- `sign(draft)` is the `Signer` operation of `fava-signer`, which defines what a builder or an
  event keeps and replaces; the signing key is this one.
- `signature(&event)` returns the BIP-340 signature over `event.id`, for an event whose id and
  author must stay fixed. The event's `pubkey` must equal `public_key()`; an event by another
  author returns a `SignerError` whose message reports a pubkey mismatch. It does not recompute or
  validate the `id`.
