# fava-signer-local

`LocalSigner` is a secp256k1 private key held in process memory. Generate a key or import one, read
its private-key bytes for storage or display, and sign Nostr events with it: BIP-340 Schnorr
signatures over an event's `id`. It suits an application that intentionally owns its key material.

## Key lifecycle

```rust,ignore
let generated = LocalSigner::generate();

// Import a decoded nsec, or 32 private-key bytes from any source.
let imported = LocalSigner::try_from(decoded_nsec)?;
let from_bytes = LocalSigner::try_from(key_bytes)?;

// Export for storage or display.
let bytes: [u8; 32] = generated.private_key_bytes();
```

- `generate()` creates a random key.
- `LocalSigner::try_from([u8; 32])` wraps an existing key that is a valid secp256k1 private key.
- `LocalSigner::try_from(Nip19)` wraps a decoded `nsec` through the same validation.
- Import failures use `fava_signer_local::Error`, a `std::error::Error`, so `?` works.
- `private_key_bytes()` returns the key bytes. A `LocalSigner` holds the key in memory; the caller
  persists the bytes.

## Signing

`LocalSigner` implements `Signer`; import the trait to call `public_key()`, `sign()` and
`signature()`. The signing future is ready on its first poll, so any executor drives it.

```rust,ignore
let signer = LocalSigner::generate();
let signed = signer.sign(event).await?;
println!("{} signed by {}", signed.id, signer.public_key());
```

- `public_key()` returns the x-only public key derived from the private key.
- `sign(draft)` is the `Signer` operation of `fava-signer`, which defines what a builder or an
  event keeps and replaces; the signing key is this one.
- `signature(&event)` returns the BIP-340 signature over `event.id`, for an event whose id and
  author stay fixed. Supply an event whose `pubkey` equals `public_key()`; the signature covers its
  `id` as given, and the caller attaches it to `sig`.
