# fava-signer-local

`LocalSigner` adapts an in-memory `nostr::Keys` key pair to `fava_accounts::Signer`, so an
application that deliberately holds a local key can attach it to `Accounts` like any other signer.

## State

`LocalSigner` owns one `Arc<nostr::Keys>`. It is always `SignerAvailability::Available`: an
in-process key pair has no "unavailable" state, so a `LocalSigner` account's
`refresh_signer_availability` call never changes anything. `LocalSigner` is `Clone` (the `Arc`
clones); every clone signs with the same key.

## Implementing `Signer`

- `public_key()` returns the wrapped keys' public key — the account identity `Accounts` uses for
  this signer.
- `availability()` always returns `Available`.
- `sign(event)` returns the wrapped key's Schnorr signature over `event.id`, as a hex `String`; it
  never returns `Err`, but it panics if `event.id` is `None` — it expects an already-finalized
  event, exactly what `Accounts` always supplies (see [Calling `Signer` directly](#calling-signer-directly)
  below for what finalizing means for a direct call).

## Using it

### Attach to Accounts and sign through the common interface

```rust
use std::sync::Arc;

use fava_accounts::Accounts;
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Keys, Kind};

let accounts = Accounts::new();
let account = accounts
    .add_signer(Arc::new(LocalSigner::new(Keys::generate())))
    .expect("local signer attaches");
accounts.select_account(account).expect("attached account is known");

let event = accounts
    .sign(EventBuilder::new(Kind::TextNote, "hello"), None)
    .expect("selected local signer signs");
assert_eq!(event.pubkey, account);
```

Attach the value as `Arc<dyn Signer>` to `Accounts` and sign through it; application code has no
reason to call `LocalSigner::sign` directly outside of a custom `Signer` implementation.

### Calling `Signer` directly

```rust
use fava_accounts::{Signer, SignerAvailability};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, FinalizeUnsignedEvent, Keys, Kind};

let signer = LocalSigner::new(Keys::generate());
let author = signer.public_key();
let mut unsigned = EventBuilder::new(Kind::TextNote, "local signature").finalize_unsigned(author);
unsigned.ensure_id();

let _signature = signer.sign(unsigned)?;
assert_eq!(signer.availability(), SignerAvailability::Available);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Signer::sign` expects a finalized event (an id already set); `Accounts` always does this
finalization before calling any signer, including `LocalSigner`.

## Boundary

This is the one local-key adapter; it does not persist a key (the application owns the `Keys`
value and its storage), select or know about any account, decide where a signed event is
published, or implement remote (NIP-46) or encrypting signing — those are separate, unbuilt signer
crates.
