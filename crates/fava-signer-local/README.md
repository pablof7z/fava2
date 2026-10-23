# fava-signer-local

`LocalSigner` adapts an in-memory `nostr::Keys` key pair to `fava_accounts::Signer`, so an
application that holds a local key can attach it to `FavaAccounts`. It always reports
`SignerAvailability::Available`. The application supplies the keys and owns their storage.

## Implementing `Signer`

- `public_key()` returns the wrapped keys' public key — the account identity `FavaAccounts` uses for
  this signer.
- `sign(event)` returns the wrapped key's Schnorr signature over `event.id`, as a hex `String`; it
  never returns `Err`, but it panics if `event.id` is `None` — it expects an already-finalized
  event, exactly what `FavaAccounts` always supplies (see [Calling `Signer` directly](#calling-signer-directly)
  below for what finalizing means for a direct call).

## Using it

### Attach to fava-accounts and sign through the common interface

Await the signing operation within Tokio.

```rust
# use std::sync::Arc;
# use fava_accounts::{FavaAccounts, SigningInput};
# use fava_signer_local::LocalSigner;
# use nostr::prelude::{EventBuilder, Keys, Kind};
# async fn example() -> Result<(), fava_accounts::SignError> {

let accounts = FavaAccounts::new();
let account = accounts.add_signer(Arc::new(LocalSigner::new(Keys::generate())));
accounts.select_account(account).expect("attached account is known");

let event = accounts
    .sign(SigningInput::Builder {
        builder: EventBuilder::new(Kind::TextNote, "hello"),
        account: None,
    })
    .await?;
assert_eq!(event.pubkey, account);
# Ok(())
# }
```

### Calling `Signer` directly

```rust
# use fava_accounts::{Signer, SignerAvailability};
# use fava_signer_local::LocalSigner;
# use nostr::prelude::{EventBuilder, FinalizeUnsignedEvent, Keys, Kind};

let signer = LocalSigner::new(Keys::generate());
let author = signer.public_key();
let mut unsigned = EventBuilder::new(Kind::TextNote, "local signature").finalize_unsigned(author);
unsigned.ensure_id();

let signature = signer.sign(unsigned)?;
println!("{signature}");
assert_eq!(signer.availability(), SignerAvailability::Available);
# Ok::<(), Box<dyn std::error::Error>>(())
```
