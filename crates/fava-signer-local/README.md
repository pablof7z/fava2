# fava-signer-local

`LocalSigner` holds an in-memory secp256k1 key and implements `fava_accounts::Signer`, so an
application that holds a local key can attach it to `FavaAccounts`. It always reports
`SignerAvailability::Available`. The application owns the key's storage.

## Creating one

- `LocalSigner::generate()` makes a new random key.
- `LocalSigner::from_private_key_bytes([u8; 32])` wraps an existing private key, or returns `None`
  when the bytes are not a valid secp256k1 private key.
- `private_key_bytes()` returns the private key bytes for an application that shows or stores it.

## Implementing `Signer`

- `public_key()` returns the key's x-only public key, the account identity `FavaAccounts` uses.
- `sign(&Event)` returns the BIP-340 signature over `event.id`, with fresh auxiliary randomness. It
  signs the id it is given, without validating or recomputing it. An event whose `pubkey` differs
  from the signer's returns `Err` with a pubkey-mismatch message.

## Using it

### Attach to fava-accounts and sign through the common interface

Await the signing operation within Tokio.

```rust
# use std::sync::Arc;
# use fava_accounts::FavaAccounts;
# use fava_event_builder::EventBuilder;
# use fava_primitives::Kind;
# use fava_signer_local::LocalSigner;
# async fn example() -> Result<(), fava_accounts::SignError> {
let accounts = FavaAccounts::new();
let account = accounts.add_signer(Arc::new(LocalSigner::generate()));

let event = EventBuilder::new().kind(Kind::TEXT_NOTE).content("hello").finalize(account).unwrap();
let signed = accounts.sign(Some(account), event).await?;
assert_eq!(signed.pubkey, account);
assert!(signed.verify().is_ok());
# Ok(())
# }
```

### Calling `Signer` directly

```rust
# use fava_accounts::{Signer, SignerAvailability};
# use fava_event_builder::EventBuilder;
# use fava_primitives::Kind;
# use fava_signer_local::LocalSigner;
let signer = LocalSigner::generate();
let event = EventBuilder::new().kind(Kind::TEXT_NOTE).content("local signature").finalize(signer.public_key())?;

let signature = signer.sign(&event)?;
println!("{signature}");
assert_eq!(signer.availability(), SignerAvailability::Available);
# Ok::<(), Box<dyn std::error::Error>>(())
```
