[← Top](../README.md) | [← Domain](../domains/signers-and-crypto.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-local-signer`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-local-signer` (860 prod LOC; 598 LOC hand-rolled `local_crypto.rs`) |
| **`fava2` counterparts** | `fava-signer-local` (418 prod LOC), `fava-nip49` (150 LOC), `fava-nip19` (294 LOC) |
| **Verdict** | `fava2` strictly better (fixes real NIP-44 spec bugs); 2 small fixes in [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) + 1 owner call |

## Contents
- [Side-by-Side](#side-by-side)
- [Actionable Fixes & Owner Call](#actionable-fixes--owner-call)
- [Where `fava2` Is Strictly Better](#where-fava2-is-strictly-better)
- [Deliberately Rejected / Superseded](#deliberately-rejected--superseded)

---

## Side-by-Side

| Dimension | `nmp-local-signer` | `fava-signer-local` + `fava-nip49` + `fava-nip19` |
|---|---|---|
| **Crypto stack** | **Two** secp256k1 stacks: `k256` (hand-rolled BIP-340/ECDH) + `nostr`->`secp256k1`; hand-rolled ChaCha20/HMAC/HKDF; `unsafe` `WipingSha256`; dead no-op `record_wipe` (`local_crypto.rs:1-598`) | **One** audited stack: `secp256k1 0.33.1` (`libsecp256k1`) + RustCrypto (`aes`, `cbc`, `chacha20`, `chacha20poly1305`, `hmac`, `hkdf`, `sha2`, `scrypt`); zero `nostr` dep; zero `unsafe` |
| **Encryption** | NIP-44 v2 only (broken max length); no NIP-04 | NIP-04 (`nip04.rs:1-34`, verified vs `openssl`) + full NIP-44 v2 (`nip44.rs:1-124`, passes full 648-line `nip44.vectors.json`) |
| **Key codecs** | Inline `nsec` parsing without `validate_segwit_padding()` (`local.rs:71-88`); no NIP-49 | Single-owner `fava-nip19` + standalone `fava-nip49` (`ncryptsec`), strict Bech32 padding + case-insensitive HRP, composed via `TryFrom` |
| **Key holder** | `Box<Sensitive<[u8; 32]>>`, non-`Clone` | `Arc<Keypair>`, `Clone` shares `Arc`, UniFFI Swift projection (`uniffi.rs:1-63`) |

---

## Actionable Fixes & Owner Call

### 1. Fast-fail cheap framing before ECDH/HKDF/RNG — [Plan `009`](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)
- **Where:** `crates/fava-signer-local/src/lib.rs:169-190`, `nip04.rs:23-29`, `nip44.rs:70-74, 94-108`.
- **Bug:** `Nip04::decrypt`, `Nip44::encrypt`, and `Nip44::decrypt` run secp256k1 `shared_x` (+ `conversation_key` + `getrandom`) **before** cheap `?iv=`/base64, `1..=65535` length, or `#`/base64-length/version-2 checks (`nmp-local-signer/src/local_crypto.rs:324-340` validated framing first).
- **Fix:** Split `nip04::parse`, `nip44::check_plaintext`, and `nip44::parse` ahead of `shared_x`.

### 2. Redacted `Debug` test + `.finish_non_exhaustive()` — [Plan `009`](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md)
- **Where:** `crates/fava-signer-local/src/lib.rs:30-37`, `tests.rs`.
- **Fix:** Switch `.finish()` to `.finish_non_exhaustive()` and add a unit test asserting `format!("{signer:?}")` includes `public_key` and `..` and contains neither private-key hex nor `nsec`.
- *(Plus `impl Encryptor for LocalSigner` — see [`nmp-signer.md`](nmp-signer.md).)*

### 3. Owner Decision: Lightweight `zeroize` buffer wiping — [Decisions](../decisions.md)
- **Where:** `crates/fava-signer-local/src/{lib.rs:24, 86, 147, nip44.rs:18-40, 75-81, 111-123}`; `crates/fava-nip49/src/lib.rs:92-107, 118-127, 139-147`.
- **Context:** `zeroize 1.9.1` is already in `Cargo.lock:4798`, and all RustCrypto crates in `fava2` ship native `zeroize` Cargo features. Wrapping `Keypair` in a 6-line `Drop` struct calling `Keypair::non_secure_erase()` + `Zeroizing` on temp buffers (`shared_x`, `conversation_key`, `okm`, `padded`, `fava-nip49` `password`/`key`/`plaintext`) is **~30 LOC** with zero custom crypto and zero `unsafe`.
- **Gate:** Excluded from [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) pending owner sign-off (`AGENTS.md`, `docs/specs/nip49.md:60-63` A9).

*(Optional non-bug note: `LocalSigner::generate` and `schnorr::sign` are the sole workspace callers of `secp256k1`'s `"rand"` feature; unifying on `getrandom::fill` + `sign_with_aux_rand` is optional cleanup, not a security defect.)*

---

## Where `fava2` Is Strictly Better

- **Fixes real NIP-44 v2 bugs in `nmp-local-signer`:**
  - `nmp-local-signer/src/local_crypto.rs:33` sets `MAX_NIP44_PLAINTEXT_LEN = 65_408` instead of `65_535`, failing 2 official NIP-44 v2 vectors (`nip44.vectors.json:500-513`).
  - `local_crypto.rs:329-345` skips `#` prefix and payload upper-bound checks (`132..=87472` b64 / `99..=65603` bytes), allowing multi-MB inputs to allocate and run ECDH before failing.
- **Zero over-validation on sign:** `fava-signer-local/src/lib.rs:117-128` checks only `event.pubkey == self.public_key` and signs `event.id` directly — no `Tag::parse`, no re-hashing, no re-verifying its own signature (`nmp-local-signer/src/local.rs:165-195`).
- **Faster & safer:** Caches `Arc<Keypair>` (no per-sign generator multiply as in `local_crypto.rs:229`), zero `unsafe` (vs `local_crypto.rs:82, 511, 515`), no non-constant-time `y_is_odd()` branch (`local_crypto.rs:259-261`).
- **Complete NIP-04 + NIP-49 + strict Bech32:** `validate_segwit_padding()` + case-insensitive HRP in `fava-nip19` and `fava-nip49`.

---

## Deliberately Rejected / Superseded

| NMP Mechanism | Why Rejected (`wtf` Trace) |
|---|---|
| 598-LOC hand-rolled `local_crypto.rs` (custom Schnorr, ChaCha20, `WipingSha256`) | Pure agent escalation (`0fb0b68f` -> `3ca15943`, session `17237/transcript^7, ^81`, 0 user messages); after `640d10da` deleted tests, production code still scans cleared buffers to feed no-op `record_wipe` (`local_crypto.rs:597`). |
| Inline `LocalKeySigner::parse` for `nsec` | Superseded by `fava-nip19` + `TryFrom<Nip19>` (`docs/specs/nip19.md:7`, `docs/specs/signer.md:600, 679` A8). |
| `"secret"` / `from_secret_bytes` naming | Rejected 2026-10-27 (`docs/specs/signer.md:545`): always `"private key"`. |
| `nostr` crate dependency | Removed across `fava2` (`docs/specs/primitives.md:11`, commit `4315de37`). |
