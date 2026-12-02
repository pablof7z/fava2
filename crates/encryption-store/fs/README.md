# fava-encryption-store-fs

An `EncryptionStore` that keeps each decrypted payload as a file in one directory.

```rust,ignore
use fava_encryption_store_fs::FsEncryptionStore;

let fava = Fava::builder(publications, cache, pool)
    .routers(routers)
    .encryption_store(FsEncryptionStore::new(app_dir.join("decrypted")))
    .build()?;
```

- A payload is `<directory>/<hash>.raw` holding the plaintext as it is. The hash is the lowercase
  hex SHA-256 of the reader's key bytes, the peer's key bytes and the ciphertext, so another account
  on the device decrypting the same event gets its own file.
- The directory is created on the first record. A record writes a temporary file and renames it
  into place; a failed write is dropped and the payload is decrypted again next time.
- The files are plaintext. Protecting the directory is the app's.
