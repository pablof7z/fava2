# fava-encryption-store

The `EncryptionStore` trait. A store keeps decrypted payloads so `fava.decrypt` asks the signer for
each payload once, and `fava.encrypt` records what it encrypted. Give one to `Fava`; without one,
every decryption asks the signer.

```rust,ignore
let fava = Fava::builder(publications, cache, pool)
    .routers(routers)
    .encryption_store(FsEncryptionStore::new(app_dir.join("decrypted")))
    .build()?;
```

`fava-encryption-store-fs` is the file adapter. Implement the trait to keep payloads elsewhere, such
as a store the app opens with device biometrics:

```rust,ignore
impl EncryptionStore for Keychain {
    fn plaintext(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str) -> Option<String> {
        self.read(&entry_name(reader, peer, ciphertext))
    }

    fn record(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str, plaintext: &str) {
        let _ = self.write(&entry_name(reader, peer, ciphertext), plaintext);
    }
}
```

- An entry is the reader's key, the peer's key and the ciphertext. The reader is the account that
  decrypts, so a second account on the device does not read the first one's plaintext by
  decrypting the same public event.
- The peer is the other party: the event's author, or the `p` tag when the reader wrote it, or the
  reader's own key for content only it reads.
- Both calls are synchronous and report no error. A store that cannot keep a payload drops it, and
  the next decryption asks the signer again.
