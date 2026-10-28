# fava-signer

The `Signer` trait and its errors. Nothing else: no registry, no current signer, no availability
polling. A signer object always exists. Whether it can answer right now (a remote signer that is
offline) is the signer's own business: its `signature` future stays pending until it can, and `Err`
is a final refusal.

```rust
# use fava_primitives::{Event, PublicKey};
# use fava_signer::{SignFuture, Signer, SignerError};
struct Refuser(PublicKey);

impl Signer for Refuser {
    fn public_key(&self) -> PublicKey {
        self.0
    }

    fn signature(&self, _event: &Event) -> SignFuture {
        Box::pin(async { Err(SignerError::new("declined")) })
    }
}
```

- `Signer::public_key()` is the identity the signer signs as.
- `Signer::signature(&event)` is what an implementer provides: a `Send + 'static` boxed future of the
  BIP-340 signature over `event.id`. Implementers return `Err` for an event whose `pubkey` is not
  their own.
- `Signer::sign(draft)` is provided: it finalizes `draft` as this signer and returns the signed
  `Event`. `draft` is an `EventBuilder` (explicit fields follow `finalize`), or an `Event` or
  `&Event`, which becomes a fresh draft: author, creation time, id and signature are cleared; kind,
  tags and content are kept. It works on `Arc<dyn Signer>` too.
- To sign an event whose id and author must stay fixed (a stored publication), call `signature`.
- `SignError` is what signing can fail with: `NoSigner`, `SignerUnavailable(pubkey)` (the author's
  signer was not provided to this process), `Signer(SignerError)` (the signer refused) or
  `Build(BuildError)` (the draft has no kind).

`fava-signer-local` provides a signer over an in-process key. `fava-scope` carries the signer an
operation uses.
