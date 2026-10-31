# fava-signer

The `Signer` trait: a Nostr signing identity. Call `sign` on any signer to turn an event builder or
an event into a signed `Event`; implement the trait to put a remote, hardware or in-process key
behind the same call.

## Sign an event

```rust,ignore
let note = signer.sign(EventBuilder::new().kind(1).content("hello")).await?;
let again = signer.sign(&note).await?; // finalized and signed afresh from note's kind, tags, content
println!("{} signed by {}", note.id, note.pubkey);
```

`sign(draft)` finalizes `draft` as `public_key()`, asks the signer for the signature and returns the
event with it attached.

- An `EventBuilder` is finalized as `EventBuilder::finalize` does: fields it sets are kept and the
  rest are filled. A preset id or author is kept, and the finalized event is passed to
  `signature` as it is. A successful signing replaces any preset signature.
- An `Event` or `&Event` becomes a fresh draft: its author, creation time, id and signature are
  cleared, and its kind, tags and content are kept. Signing another author's event this way makes
  a new event by this signer.
- `sign` is callable on a concrete signer and on `Arc<dyn Signer>`. The returned future is
  `Send + 'static`.
- It fails with `SignError::Build` when the draft has no kind, and with `SignError::Signer` when
  the signer's `signature` refuses.

## Sign a fixed event

To sign an event whose id, author, creation time and content must stay fixed, such as a retained
publication, call `signature` and attach the result. Only `sig` is filled or replaced.

```rust,ignore
event.sig = Some(signer.signature(&event).await?);
```

`signature` returns a `Signature` over the supplied `event.id`, or the signer's `SignerError`.

## Implement a signer

```rust,ignore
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

- `public_key()` is the identity the signer signs as.
- `signature(&event)` returns a boxed `Send + 'static` future of the BIP-340 signature over
  `event.id`, signing the id as it stands, or a `SignerError` for a refusal. Refuse an event whose
  `pubkey` is not `public_key()` with a `SignerError`.
- A signer that cannot answer right now (a remote signer that is offline) keeps its future pending
  and owns that waiting; `Err` is a final refusal. Dropping the future abandons the request.
- `sign` is provided by the trait.
