# fava-signer-local

`LocalSigner` is a secp256k1 private key held in process memory that signs Nostr events. Generate a
key or import one, export it for storage, and attach it to `FavaAccounts` as an account's signer.
After that, `FavaAccounts::sign` signs events with it.

## Generate, import, export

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
- `private_key_bytes()` returns the key bytes. Persisting them is the application's job; a
  `LocalSigner` holds the key in memory only.
- `public_key()` returns the x-only public key, which is the account identity.

## Attach and sign

`add_signer` returns the account's public key; pass it to `sign` along with a finalized event
authored by that key. Await within Tokio.

```rust
# use std::sync::Arc;
# use fava_accounts::FavaAccounts;
# use fava_primitives::Event;
# use fava_signer_local::LocalSigner;
# async fn example(signer: LocalSigner, event: Event) -> Result<(), fava_accounts::SignError> {
let accounts = FavaAccounts::new();
let account = accounts.add_signer(Arc::new(signer));

let signed = accounts.sign(Some(account), event).await?;
assert_eq!(signed.pubkey, account);
assert!(signed.verify().is_ok());
# Ok(())
# }
```

- The event's `pubkey` must be the signer's. An event by another author fails with
  `SignError::Signer` whose message reports a pubkey mismatch.
- The signature is made over the `id` the event carries; the signer does not recompute it, so
  finalize the event first.
- The signature is BIP-340, and `signed.verify()` checks it.
