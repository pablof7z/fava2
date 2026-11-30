[← Top](../README.md) | [← Domain](../domains/signers-and-crypto.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-signer`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-signer` (+ `nmp-runtime` session/signer glue) |
| **`fava2` counterparts** | `fava-signer`, `fava-signer-local`, `fava-encryption-store`, `fava-encryption-store-fs`, `fava-scope` |
| **Verdict** | `fava2` strictly better; 2 small fixes in [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) |

## Contents
- [Side-by-Side](#side-by-side)
- [Actionable Fixes & Watch Items](#actionable-fixes--watch-items)
- [Where `fava2` Is Strictly Better](#where-fava2-is-strictly-better)
- [Deliberately Rejected / Superseded](#deliberately-rejected--superseded)

---

## Side-by-Side

| Dimension | `nmp-signer` (+ `nmp-runtime`) | `fava2` (`fava-signer`, `fava-encryption-store*`, `fava-scope`) |
|---|---|---|
| **Contract** | Split `SigningCapability` + `CryptoCapability`, 4 mirror types (`nmp-signer/src/{capability,value}.rs`) | One `Signer` trait (`public_key`, `signature`, `nip04()`, `nip44()`) directly over `fava-primitives` (`crates/fava-signer/src/lib.rs:18-100`) |
| **Async model** | 535-LOC `Mutex`+`Condvar`+`Waker` `Door<T>` + `SignerOp` + `Canceller` (`op.rs:20-481`), duplicated in `nmp-runtime/src/auth.rs:111-488` | 1-line `SignerFuture<T> = Pin<Box<dyn Future<Output = Result<T, SignerError>> + Send + 'static>>` (`lib.rs:14`), runtime-free, drop-cancellable |
| **Signing** | `sign(SignerUnsignedEvent) -> SignerOp<SignerSignedEvent>`; runtime re-parses and re-verifies signature (`nmp-runtime/src/sign_event.rs:485-507`) | `signature(&Event) -> SignerFuture<Signature>`; provided `sign(draft)` attaches signature without re-verifying (`lib.rs:33, 57-73`) |
| **Encryption** | NIP-44 only (`CryptoCapability`); never wired into `Engine`/`SignerRegistry` (`identity_sessions.rs:236-239`); no NIP-04; no cache | `Option<&dyn Encryption>` for `nip04()`/`nip44()`; auto-detect `decrypt`; `peer()` helper; `Draft::encrypt` writes NIP-44; `fava-encryption-store` + `fava-encryption-store-fs` decrypt-once cache |
| **Errors** | 5-variant `SignerError { Rejected, InvalidResponse, Unavailable, Timeout, Disconnected }` | Opaque `SignerError { message }` + caller enums `SignError`, `EncryptionError` (`lib.rs:185-249`) |
| **Identity / sessions** | `Option<SignerPublicKey>`, `is_available()`, `persistence_descriptor()`, `SignerRegistry`, binary `NMPSESS\0` (`session.rs:8-401`) | Infallible `public_key() -> PublicKey`; `fava-scope::Session { Signer, ReadOnly }` + 4-field `Scope`; `Fava::log_in` -> `FavaPublications::bind_signer` |

---

## Actionable Fixes & Watch Items

### 1. Fix `fava-encryption-store-fs` `.partial` same-process race — [Plan `009`](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)
- **Where:** `crates/encryption-store/fs/src/lib.rs:55-60`.
- **Bug:** Concurrent `Fava::decrypt`/`Fava::encrypt` tasks for the same `(reader, peer, ciphertext)` share `<hash>.<pid>.partial`. Thread B's `fs::write` (`O_TRUNC`) races Thread A's `fs::rename`, risking a permanently cached truncated/empty `<hash>.raw`.
- **Fix:** Add module-level `AtomicU64` suffix (`<hash>.<pid>.<seq>.partial`) and remove `&partial` on write/rename error.

### 2. Add `impl Encryptor for LocalSigner` — [Plan `009`](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)
- **Where:** `crates/fava-signer/src/lib.rs:104-118`, `crates/fava-signer-local/src/lib.rs:104-139`, `Cargo.toml:30`.
- **Bug:** Only `dyn Signer` and `Arc<E>` implement `Encryptor`; `draft.encrypt(&local_signer)` fails to compile without manual `&dyn Signer` coercion.
- **Fix:** Promote `fava-event-builder` from dev-dep to normal dep in `fava-signer-local` and delegate `Encryptor::encrypt` to `<dyn Signer as Encryptor>::encrypt`.

### 3. Watch items (defer — do not build now)
- **Lightweight `zeroize` in `fava-signer-local` / `fava-nip49`:** ~30 LOC optional hardening; gated on owner approval ([Decisions](../decisions.md); see [`nmp-local-signer.md`](nmp-local-signer.md)).
- **`Session::PartialEq` fat-pointer identity:** `crates/fava-scope/src/lib.rs:41-49` uses `Arc::ptr_eq`, while `crates/fava-signer-local/src/uniffi.rs:54-57` allocates a fresh `Arc` per `.signer()` call. No production breakage today (`crates/fava/src/lib.rs:299` compares `current_pubkey` by value).
- **Granular `SignerError` / `EncryptionError` variants:** Defer until NIP-46/NIP-55 or DM UI needs to distinguish corrupt ciphertext vs user denial vs revoked remote session (`crates/fava-publications/src/lib.rs:603`).
- **Synchronous `EncryptionStore` trait (`docs/specs/fava.md:745-749` A51):** Keep sync (YAGNI); revisit only if a per-read async biometric adapter is built.

---

## Where `fava2` Is Strictly Better

- **Structural capability discovery:** `signer.nip04()` / `signer.nip44() -> Option<&dyn Encryption>` (`48997/transcript^192`) fails synchronously with `EncryptionError::NoEncryption` before building or publishing.
- **Complete encryption stack:** NIP-04 (`?iv=`) + NIP-44 decrypt, NIP-44 write upgrade (`Draft::encrypt` pins author), centralized `fava_signer::peer(&event, reader)`, and per-`(reader, peer, ciphertext)` decrypt-once cache (`fava-encryption-store-fs`).
- **Zero-boilerplate async & UniFFI:** 1-line `SignerFuture<T>` + ~100-LOC `AnySigner` projection (`fava-signer/src/uniffi.rs`, `fava-scope/src/uniffi.rs`, `fava-signer-local/src/uniffi.rs`) vs 1,500+ LOC of `Door`/`PolicyDoor`/`sign_event` and a 1,200-LOC FFI bridge.
- **Infallible identity & zero registry:** `public_key() -> PublicKey` eliminates `Option<SignerPublicKey>` and `AddSignerError::{MissingPublicKey, RegistryFull}`.

---

## Deliberately Rejected / Superseded

| NMP Mechanism | Evidence / Ruling |
|---|---|
| `is_available() -> bool`, `SignerRegistry`, `Effect::RearmSignerIfAvailable` | Rejected 2026-10-28 (`48802/transcript^9`, `docs/specs/signer.md:573-581, 646-652` A2): remote signers hold pending futures. |
| `SigningProviderDescriptor`, `persistence_descriptor()`, `NMPSESS\0` codec | Deleted 2026-09-06 (`docs/specs/signer.md:314-325`); `Fava::new` takes no signers (`docs/specs/scope.md:859`). |
| Returning `SignerSignedEvent` + downstream self-verification (`InvalidResponse`) | Rejected (`docs/specs/signer.md:477-500`): *"Signers return signtures. that's it."* |
| 535-LOC `SignerOp`/`Door`/`Canceller` | Superseded by `SignerFuture<T>` (`docs/specs/signer.md:524`, `48802/transcript^196-230`). |
| Mirror value types (`SignerUnsignedEvent`, etc.) | Superseded by owned `fava-primitives` (`48301/transcript^399`). |
| `"accounts"` naming & registry capacity caps | Rejected (`docs/specs/signer.md:352`, `docs/specs/scope.md:857-867`, `docs/specs/boundaries.md:457`). |
| NIP-46 remote signer | Parked by user (`docs/specs/signer.md:452, 628`). |
