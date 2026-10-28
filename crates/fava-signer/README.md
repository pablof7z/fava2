# fava-signer

The `Signer` trait and its errors. Nothing else: no registry, no current signer, no availability
polling. A signer object always exists. Whether it can answer right now (a remote signer that is
offline) is the signer's own business: its `sign` future stays pending until it can, and `Err` is a
final refusal.

```rust
# use fava_primitives::{Event, PublicKey};
# use fava_signer::{SignFuture, Signer, SignerError};
struct Refuser(PublicKey);

impl Signer for Refuser {
    fn public_key(&self) -> PublicKey {
        self.0
    }

    fn sign(&self, _event: &Event) -> SignFuture {
        Box::pin(async { Err(SignerError::new("declined")) })
    }
}
```

- `Signer::public_key()` is the identity the signer signs as.
- `Signer::sign(&event)` returns a `Send + 'static` boxed future of the BIP-340 signature over
  `event.id`. Implementers return `Err` for an event whose `pubkey` is not their own.
- `SignError` is what signing an event can fail with: `NoSigner`, `SignerUnavailable(pubkey)` (the
  author's signer was not provided to this process) or `Signer(SignerError)` (the signer refused).

`fava-signer-local` provides a signer over an in-process key. `fava-scope` carries the signer an
operation uses.
