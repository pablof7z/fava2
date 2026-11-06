# fava-signer

The `Signer` trait: a Nostr signing identity. Call `sign` on any signer to turn an event builder or
an event into a signed `Event`, `decrypt` to read an event's encrypted content, and `nip04()` or
`nip44()` to encrypt and decrypt with one NIP; implement
the trait to put a remote, hardware or in-process key behind the same calls.

## Sign an event

```rust,ignore
let note = signer.sign(EventBuilder::new().kind(1).set_content("hello")).await?;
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

## Encrypt and decrypt

A signer's NIP-04 and NIP-44 (version 2) encryption are parts it has or lacks. `nip04()` and
`nip44()` return `Option<&dyn Encryption>`; asking is the capability check.

```rust,ignore
let nip44 = signer.nip44().ok_or(EditError::NoNip44)?; // refuse before building anything
let content = nip44.encrypt(signer.public_key(), &private_items).await?;
let items = nip44.decrypt(signer.public_key(), &event.content).await?;
```

- `encrypt(peer, plaintext)` and `decrypt(peer, ciphertext)` return a `SignerFuture<String>`. The
  peer is the other party; use the signer's own public key for content only its owner reads. The
  text is the NIP's own payload text.
- A signer without encryption returns `None` and nothing else is needed. `Arc<dyn Signer>` forwards
  both parts.
- `Err` is a final refusal, including a ciphertext that does not decrypt. A signer that cannot
  answer right now keeps the future pending, as with `signature`.
- A part encrypts and decrypts the text it is given.

## Decrypt an event, encrypt a draft

```rust,ignore
let peer = fava_signer::peer(&event, signer.public_key());
let plaintext = signer.decrypt(peer, &event.content).await?;

let draft = EventBuilder::new().kind(4).tag_pubkey(bob).set_content(Encrypted::to(bob, "hi"));
let draft = draft.encrypt(&signer).await?; // signer: Arc<dyn Signer>
```

- `decrypt(peer, ciphertext)` reads a text with `?iv=` as NIP-04 and any other as NIP-44. A signer
  without that part fails at once with `EncryptionError::NoEncryption`.
- `peer(&event, reader)` is the other party: the author when someone else wrote the event. When the
  reader wrote it: the reader for a replaceable or addressable kind (a list kept for itself), else
  the first `p` tag naming a key, else the reader.
- `dyn Signer` implements `fava_event_builder::Encryptor`: a draft's `encrypt(&signer)` writes
  NIP-44 from the signer's key, which becomes the author.
- `EncryptionError` is `NoSigner`, `NoEncryption` or `Signer(SignerError)`. `fava.decrypt` and
  `fava.encrypt` return it too.

## Implement a signer

```rust,ignore
struct Refuser(PublicKey);

impl Signer for Refuser {
    fn public_key(&self) -> PublicKey {
        self.0
    }

    fn signature(&self, _event: &Event) -> SignerFuture<Signature> {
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
- `nip04()` and `nip44()` are provided and return `None`. A signer with encryption returns
  `Some(&dyn Encryption)` from them; implement `Encryption`'s `encrypt` and `decrypt` as
  `SignerFuture<String>` with the same pending-or-final-refusal rule as `signature`.

## Swift

With the `uniffi` feature the crate exports `AnySigner`, an empty trait with `Signer` as
supertrait, and `SignError` as an object with `description()`. Swift does not implement `Signer`: a
signer crate implements `AnySigner` for its signer and hands out an `Arc<dyn AnySigner>`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
