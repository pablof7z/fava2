# fava-signer-local

`fava-signer-local` adapts a local `nostr::Keys` value to the
`fava_accounts::Signer` contract. It is useful when an application deliberately
holds a local key and wants Accounts to use it through the common signer
interface.

## Responsibilities and owned state

`LocalSigner` owns one in-memory `Keys` value. It reports that signer as
available and produces signed events for its own public key. Account selection,
session persistence, event acceptance, and publication delivery belong to
other crates.

## Sign an unsigned event through the common signer interface

```rust
use fava_accounts::{Signer, SignerAvailability};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, FinalizeUnsignedEvent, Keys, Kind};

let signer = LocalSigner::new(Keys::generate());
let author = signer.public_key();
let unsigned = EventBuilder::new(Kind::TextNote, "local signature")
    .finalize_unsigned(author);
let event = signer.sign(unsigned)?;

assert_eq!(event.pubkey, author);
assert_eq!(signer.availability(), SignerAvailability::Available);
# Ok::<(), Box<dyn std::error::Error>>(())
```

In a Fava application, attach the value as `Arc<dyn Signer>` to `Accounts`
rather than having product code sign around the account owner.

## Boundary

This is an in-memory local-key adapter. It does not persist a key, select an
account, or decide where a signed event is published.
