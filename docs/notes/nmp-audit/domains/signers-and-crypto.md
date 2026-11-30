[← Top](../README.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Signers & Crypto

**Scope:** `nmp-signer`, `nmp-local-signer` vs `fava-signer`, `fava-signer-local`, `fava-encryption-store`, `fava-encryption-store-fs`, `fava-nip49`, `fava-nip19`, `fava-scope`, `fava`.

## Contents
- [Summary](#summary)
- [Crate Map](#crate-map)
- [Actionable Fixes (Plan 009)](#actionable-fixes-plan-009)
- [Owner Decisions](#owner-decisions)
- [Permanently Rejected Patterns](#permanently-rejected-patterns)

---

## Summary

- **`fava2` beats NMP across the board:** 1-line standard `SignerFuture<T>` replaces 535-LOC `SignerOp`/`Door`/`Canceller` (+ 370-LOC duplicate `PolicyDoor`); single audited `libsecp256k1` + RustCrypto stack with zero `unsafe` replaces 598-LOC hand-rolled `k256` crypto; full NIP-04 + NIP-44 + auto-upgrade + decrypt-once `fava-encryption-store` + standalone `fava-nip49` replace NIP-44-only un-wired `CryptoCapability`.
- **Plan `009` fixes 4 small, verified bugs/hygiene items** in `fava-encryption-store-fs` and `fava-signer-local` (`.partial` write race, missing `impl Encryptor for LocalSigner`, ECDH before cheap framing checks, `Debug` redaction test + `.finish_non_exhaustive()`).
- **1 owner decision** remains: optional ~30-LOC `zeroize` wiring in `fava-signer-local` and `fava-nip49` (using `zeroize 1.9.1` already in `Cargo.lock`).

---

## Crate Map

| NMP Crate | `fava2` Counterpart(s) | Verdict | Plan / Decision |
|---|---|---|---|
| [`nmp-signer`](../crates/nmp-signer.md) | `fava-signer`, `fava-signer-local`, `fava-encryption-store`, `fava-encryption-store-fs`, `fava-scope` | `fava2` strictly better; 2 small fixes | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) · [Decisions](../decisions.md) |
| [`nmp-local-signer`](../crates/nmp-local-signer.md) | `fava-signer-local`, `fava-nip49`, `fava-nip19`, `fava-primitives` | `fava2` strictly better; 2 small fixes + optional `zeroize` call | [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md) · [Decisions](../decisions.md) |

---

## Actionable Fixes ([Plan `009`](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md))

| Item | Crate & Location | Fix |
|---|---|---|
| Same-process `.partial` write race | `fava-encryption-store-fs` (`crates/encryption-store/fs/src/lib.rs:55-60`) | Append `AtomicU64` sequence to `<hash>.<pid>.<seq>.partial`; remove temp file on error. |
| Missing `impl Encryptor for LocalSigner` | `fava-signer-local` (`crates/fava-signer-local/src/lib.rs:104-139`, `Cargo.toml:30`) | Promote `fava-event-builder` to normal dep; implement `Encryptor for LocalSigner` so `draft.encrypt(&local_signer)` compiles. |
| ECDH/HKDF/RNG before cheap framing checks | `fava-signer-local` (`lib.rs:169-190`, `nip04.rs:23-29`, `nip44.rs:70-74, 94-108`) | Run `?iv=`/base64, `1..=65535` length, and `#`/base64/version-2 checks before `shared_x`, `conversation_key`, and `random()`. |
| `Debug` redaction test & `.finish_non_exhaustive()` | `fava-signer-local` (`lib.rs:30-37`, `tests.rs`) | Switch `Debug` to `.finish_non_exhaustive()`; assert `format!("{signer:?}")` redacts private-key hex/`nsec`. |

*Low-priority watch item (no immediate change):* `Session::PartialEq` uses `Arc::ptr_eq` (`crates/fava-scope/src/lib.rs:41-49`) while `fava-signer-local/src/uniffi.rs:54-57` allocates a fresh `Arc` per call (`Session::eq` has no failing production caller today).

---

## Owner Decisions

| Decision | Scope | Reference |
|---|---|---|
| Lightweight `zeroize` buffer wiping in `fava-signer-local` & `fava-nip49` | ~30 LOC using already-locked `zeroize 1.9.1` + RustCrypto `zeroize` features + 6-line `Drop` wrapper calling `Keypair::non_secure_erase()`. Gated per `AGENTS.md` & `docs/specs/nip49.md:60-63` (A9). Explicitly excluded from [Plan 009](../../../../specs/009-fava-reactivity-and-facade-hygiene/plan.md). | [Decisions](../decisions.md) |

---

## Permanently Rejected Patterns

| NMP Pattern | Why Rejected in `fava2` |
|---|---|
| 598-LOC hand-rolled `k256` BIP-340/ChaCha20/HMAC/HKDF/`unsafe` `WipingSha256` (`nmp-local-signer/src/local_crypto.rs`) | Agent-escalated (`17237/transcript^7, ^81`, 0 user messages); replaced by `secp256k1 0.33.1` + RustCrypto with zero `unsafe`. |
| `is_available() -> bool`, `SignerRegistry`, `Effect::RearmSignerIfAvailable` | Rejected 2026-10-28 (`48802/transcript^9`, `docs/specs/signer.md:573-581, 646-652` A2): remote signers hold pending `SignerFuture`s. |
| `SigningProviderDescriptor`, `persistence_descriptor()`, `NMPSESS\0` session codec | Deleted 2026-09-06 (`docs/specs/signer.md:314-325`); apps persist `private_key_bytes()` / `fava-nip49` themselves. |
| Returning `SignerSignedEvent` & re-verifying own signer's signature (`SignerError::InvalidResponse`) | Rejected (`docs/specs/signer.md:477-500`): signers return `Signature` only; no downstream self-verification. |
| 535-LOC `SignerOp` / `Door` / `Canceller` + mirror value types (`SignerUnsignedEvent`, etc.) | Replaced by `SignerFuture<T>` (`fava-signer/src/lib.rs:14`) and `fava-primitives` types directly. |
| Inline `nsec` parsing in local signer & `"secret"` naming | Owned by `fava-nip19` (`TryFrom<Nip19>`); `"private key"` naming per `docs/specs/signer.md:545`. |
