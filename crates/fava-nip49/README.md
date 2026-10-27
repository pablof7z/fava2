# fava-nip49

Encrypts a Nostr private key with a password into an `ncryptsec` string, and decrypts it back, for
apps that store or exchange password-protected keys. It implements the full
[NIP-49](https://github.com/nostr-protocol/nips/blob/master/49.md) version 2 algorithm and its
`ncryptsec` Bech32 encoding. The password is NFKC-normalized and stretched with scrypt into a key
for XChaCha20-Poly1305, which encrypts the 32 private key bytes. The key security byte is
authenticated as associated data.

Keys are raw 32-byte values. The caller decides whether they form a valid secp256k1 private key.

## Encrypt a private key

`encrypt(private_key, password, log_n, key_security)` returns the `ncryptsec` string. The caller
chooses the scrypt cost: the work factor is `2^log_n`. Every call draws a fresh 16-byte salt and 24-byte nonce from the
operating system; if entropy is unavailable the call fails.

```rust
# let private_key = [1u8; 32];
use fava_nip49::{KeySecurity, encrypt};

let ncryptsec = encrypt(private_key, "mypassword", 16, KeySecurity::Untracked)?;
# Ok::<(), fava_nip49::Error>(())
```

`KeySecurity` records what the encrypting application knows about how the key was handled:

| Variant | Stored byte | Meaning |
| --- | --- | --- |
| `Insecure` | 0 | Known to have been handled insecurely |
| `NotKnownInsecure` | 1 | Not known to have been handled insecurely |
| `Untracked` | 2 | The application does not track key handling |

## Decrypt an `ncryptsec`

`decrypt(ncryptsec, password)` returns the 32 private key bytes. The prefix is accepted in either
letter case. The stored key security byte is authenticated exactly as stored and is not returned.

```rust
# use fava_nip49::{KeySecurity, encrypt};
# let ncryptsec = encrypt([1u8; 32], "mypassword", 16, KeySecurity::Untracked)?;
use fava_nip49::decrypt;

let private_key = decrypt(&ncryptsec, "mypassword")?;
assert_eq!(private_key, [1u8; 32]);
# Ok::<(), fava_nip49::Error>(())
```

For a well-formed `ncryptsec`, a wrong password or an altered salt, nonce, key security byte,
ciphertext or tag fails authentication with one error. Malformed encoding, an unsupported version
and invalid scrypt parameters fail separately.

## Use with a signer

The decrypted bytes go straight to a signer that takes raw private keys, and its key encrypts back.

```rust
# use fava_nip49::{KeySecurity, decrypt, encrypt};
# let ncryptsec = encrypt([1u8; 32], "mypassword", 16, KeySecurity::Untracked)?;
use fava_signer_local::LocalSigner;

let signer = LocalSigner::from_private_key_bytes(decrypt(&ncryptsec, "mypassword")?)
    .expect("a valid private key");
let exported = encrypt(signer.private_key_bytes(), "mypassword", 16, KeySecurity::Untracked)?;
# Ok::<(), fava_nip49::Error>(())
```

## Format rules

An `ncryptsec` is original Bech32 (not Bech32m) with the prefix `ncryptsec`, canonical padding and
a 91-byte payload: version (2), `log_n`, salt (16), nonce (24), key security (1) and ciphertext
(48). Decryption rejects any other length or version. Any stored key security byte, including a
value outside the three `KeySecurity` variants, is accepted when it authenticates. Scrypt
parameters the scrypt library rejects fail in both directions.

## Memory

NIP-49 says implementations should clear the password and key from memory after use.
`fava-nip49` takes the password as a borrowed `&str` and the key as a copied `[u8; 32]`, so it
cannot erase the caller's buffers. It makes no memory-erasure guarantee for caller buffers or
its own internal copies.
