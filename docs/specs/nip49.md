# fava-nip49

NIP-49 password encryption and decryption of Nostr private keys as `ncryptsec` strings.

## Requested

> so an app would do what like
>
> let signer = LocalSigner::new(FavaNip49::decode("ncryptsec1....", "mypassword"))
>
> and then
>
> FavaNip49::encode(signer.private_key, "mypassword")
>
> something like that?

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. The code
is the user's illustration of the workflow, not settled names.

> implement

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. An agent
proposed a separate complete `fava-nip49` crate with ordinary signer composition; the user agreed.

Adjacent ([Miscellaneous](misc.md), [Product](product.md#key-terminology)): private keys are
hex, called "private key" and never "secret". Adjacent ([Boundaries](boundaries.md)): signing
belongs to the signer crates.

## Assumptions

- A1. **Owner.** `fava-nip49` owns the full NIP-49 algorithm and the `ncryptsec` Bech32 envelope.
  It has no fava production dependency. `fava-nip19` and `fava-signer-local` keep their
  contracts; `fava-signer-local` is a dev-dependency used by one composition test.
- A2. **API.** Exactly `encrypt(private_key: [u8; 32], password: &str, log_n: u8, key_security:
  KeySecurity) -> Result<String, Error>` and `decrypt(ncryptsec: &str, password: &str) ->
  Result<[u8; 32], Error>`. The names follow the Rust codec convention of `fava-nip19`, not the
  user's illustrative `decode`/`encode`. There is no options struct, default work factor, key
  wrapper or metadata-returning function.
- A3. **Key security.** `KeySecurity` has `Insecure` (0), `NotKnownInsecure` (1) and `Untracked`
  (2). Value 1 means not known to have been handled insecurely; it does not claim security.
  `decrypt` authenticates the stored byte exactly as stored, accepting values outside the three
  variants if they authenticate, and does not return it.
- A4. **Algorithm.** Version 2. Payload of 91 bytes: version, `log_n`, 16-byte salt, 24-byte
  nonce, key security byte, 48-byte ciphertext. The password is NFKC-normalized, stretched with
  scrypt (`log_n`, r = 8, p = 1, 32 bytes), and used with XChaCha20-Poly1305 with the key security
  byte as associated data. Salt and nonce are fresh from the operating system's fallible entropy
  on every encryption. The protocol source is
  <https://raw.githubusercontent.com/nostr-protocol/nips/master/49.md>.
- A5. **Envelope.** Original Bech32, never Bech32m; prefix `ncryptsec`, matched
  case-insensitively; canonical padding; payload length 91; version 2.
- A6. **Raw bytes.** Keys are 32 raw bytes, not checked for curve validity; the existing signer
  validates when a key is imported.
- A7. **Parameters and passwords.** Scrypt parameter validity is whatever the scrypt library
  enforces, in both directions. `fava-nip49` adds no work-factor minimum or maximum, password
  restriction or resource guardrail.
- A8. **Errors.** `Error` wraps a static message. For a well-formed `ncryptsec`, a wrong
  password or an altered salt, nonce, key security byte, ciphertext or tag shares one
  authentication error; malformed encoding, an unsupported version and invalid scrypt parameters
  fail separately. There is no error catalogue.
- A9. **Memory.** NIP-49 says implementations should clear the password and key from memory after
  use. The API borrows the password and copies the key array, so it cannot erase the caller's
  copies. `fava-nip49` makes no memory-erasure guarantee for caller buffers or its own internal
  copies, and adds no erasure dependency or policy.
- A10. **Tests.** Tests cover the official decryption vector, the official NFKC equivalence,
  deterministic encryption against the official vector, fresh entropy, authentication failures,
  scrypt parameter errors, malformed encodings and a `LocalSigner` import and export. Signature
  verification is tested only in `fava-signer-local`.

## Design

`encrypt` draws a salt and nonce, derives a key from the normalized password, encrypts the 32
private key bytes with the key security byte as associated data, and returns the Bech32 text of
the 91-byte payload. `decrypt` reverses it: Bech32 and padding, prefix, length and version checks,
key derivation from the stored `log_n` and salt, then authenticated decryption.

An application imports a stored key with
`LocalSigner::from_private_key_bytes(fava_nip49::decrypt(text, password)?)` and exports one with
`fava_nip49::encrypt(signer.private_key_bytes(), password, log_n, key_security)`.
