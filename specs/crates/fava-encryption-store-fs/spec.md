# Feature Specification: `fava-encryption-store-fs`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-encryption-store-fs`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus Claude session archive `9417d933-227f-4a70-a9e7-fac540112da7.jsonl` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-encryption-store-fs` (`crates/encryption-store/fs`) is the simple filesystem adapter implementing `fava-encryption-store::EncryptionStore`. It caches decrypted payloads as raw files in an app-provided directory so each payload only needs to be decrypted once across reads and app restarts.

- **Owns**:
  - `FsEncryptionStore::new(directory)` storing each decrypted plaintext on disk as `<directory>/<hash>.raw`, where `<hash>` is the lowercase hex SHA-256 of the reader's public key bytes, the peer's public key bytes, and the ciphertext UTF-8 bytes.
  - Returning `None` on a cache miss (including before the directory exists) and returning `Some(plaintext)` on a cache hit for the exact `(reader, peer, ciphertext)` triple.
  - Lazy creation of the target directory on first `record(...)`.
  - Isolating cached entries across different readers, different peers, and different ciphertexts.
  - Persisting recorded plaintexts across reopening the same directory in a fresh `FsEncryptionStore`.
- **Does NOT own**:
  - The `EncryptionStore` trait definition (`fava-encryption-store` owns the trait).
  - Decryption, encryption, signer calls, peer resolution, or wiring the store into `Fava` (`fava` owns `FavaBuilder::encryption_store`, `fava.decrypt`, `fava.encrypt`, and `Encryptor for Fava`; `fava-signer` and `fava-signer-local` own NIP-04/NIP-44 crypto).
  - Encryption at rest, keychain storage, or device-biometric unlocking (separate adapters live beside this crate under `crates/encryption-store/<adapter>`; protecting the directory is the app's concern).
  - Event caching (`fava-event-store`), mutating `Event::content`, or list decryption (`fava-nip51`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-12 18:05 | `digdig` `17539/transcript^12336` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | Local device persistence does not require mandatory encryption-at-rest; persisting plaintext locally is allowed. |
| 2026-11-06 09:55 | `digdig` `49962/transcript^718` / Claude archive `9417d933` line 758 (`docs/EXPLICIT_REQUIREMENTS.md` L473) | `fava-new` | Once a payload has been decrypted, support decrypting it once and storing the decrypted payload so apps (e.g. DMs) do not re-decrypt every message on every run. |
| 2026-11-06 10:10 | `digdig` `49962/transcript^879` / Claude archive `9417d933` line 925 | `fava-new` | Lookup asks whether a decrypted payload matching the ciphertext hash is already stored; if present, skip decrypting and return the stored plaintext. |
| 2026-11-06 10:16 | `digdig` `49962/transcript^890` / Claude archive `9417d933` line 937 (`docs/EXPLICIT_REQUIREMENTS.md` L475) | `fava-new` | Decrypted payloads deserve their own `encryption-store` with its own backing rather than living in `fava-event-store`, because some apps may use device biometrics to open decrypted stores. |
| 2026-11-06 10:41 | `digdig` `49962/transcript^915` / Claude archive `9417d933` line 964 (`docs/EXPLICIT_REQUIREMENTS.md` L477) | `fava-new` | Rejected the name `fava-plaintext`; `fava.encrypt()` and `fava.decrypt()` check an optional `encryption-store` by hash. |
| 2026-11-06 11:03 | `digdig` `49962/transcript^962` / Claude archive `9417d933` line 1014 (`docs/EXPLICIT_REQUIREMENTS.md` L485) | `fava-new` | Approved the design (`"ok, go ahead"`) and requested a simple KISS filesystem adapter storing decrypted payloads at `[store-path]/[encrypted-hash].raw`. |
| 2026-11-06 11:05 | `digdig` `49962/transcript^983` / Claude archive `9417d933` line 1036 (`docs/EXPLICIT_REQUIREMENTS.md` L487) | `fava-new` | Placed `fava-encryption-store-fs` under `crates/encryption-store/` so future adapters sit alongside it. (Follows assistant note at `9417d933` line 1030 that the single-hash filename covers `(reader, peer, ciphertext)` so a second account on the same device cannot read the first account's cached plaintext.) |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly requested or approved by Pablo and owned by `fava-encryption-store-fs` are encoded in the executable BDD suite (`crates/encryption-store/fs/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Cache decrypted payloads as `<hash>.raw` files and report misses (Priority: P1)

An app opens `FsEncryptionStore::new(directory)`. Before any payload has been recorded for a `(reader, peer, ciphertext)` triple, looking it up returns `None` without creating the directory. Once a decrypted payload is recorded, `fava-encryption-store-fs` lazily creates the directory, writes `<directory>/<hash>.raw` holding the exact plaintext, and returns `Some(plaintext)` on subsequent reads.

**Why this priority**: Decrypt-once caching on disk in `[store-path]/[encrypted-hash].raw` and returning `None` on a miss are the core purpose of `fava-encryption-store-fs`.

**Independent Test**: Construct `FsEncryptionStore::new(temp_dir)` pointing to a non-existent directory, confirm `plaintext(...)` returns `None` and the directory does not exist yet, call `record(...)`, confirm `<hash>.raw` exists on disk with the exact plaintext, and confirm `plaintext(...)` returns `Some(plaintext)`.

**Acceptance Scenarios** (`crates/encryption-store/fs/tests/features/decrypted_payload_cache.feature`):

1. **Given** a fresh filesystem encryption store at an uncreated directory, **When** `alice` looks up ciphertext `"nip44:unseen-payload"` from peer `bob`, **Then** the lookup misses and the store directory has not been created. *(Maps to `FR-001`, `FR-002`)*
2. **Given** a fresh filesystem encryption store at an uncreated directory, **When** `alice` records plaintext `"hey pablo, lunch tomorrow?"` for peer `bob` and ciphertext `"q0F3base64?iv=Zm9v"`, **Then** looking up ciphertext `"q0F3base64?iv=Zm9v"` as `alice` with peer `bob` returns `"hey pablo, lunch tomorrow?"`, and the store directory contains exactly one `.raw` file whose contents are `"hey pablo, lunch tomorrow?"`. *(Maps to `FR-001`, `FR-002`)*

---

### User Story 2 - Persist cached plaintexts across reopening the store (Priority: P1)

When an app restarts and constructs a new `FsEncryptionStore::new(directory)` pointing at the same directory, previously recorded decrypted payloads (including UTF-8 and multi-line text) are read back from disk without decrypting again.

**Why this priority**: Pablo specifically motivated the encryption store with a DM app restarting across runs without re-decrypting all historical messages.

**Independent Test**: Record multiple plaintexts in one `FsEncryptionStore` instance, drop it, open a new `FsEncryptionStore::new(same_dir)`, and read back every recorded plaintext.

**Acceptance Scenarios** (`crates/encryption-store/fs/tests/features/decrypted_payload_cache.feature`):

1. **Given** a fresh filesystem encryption store at an uncreated directory, **When** `alice` records plaintext `"hola mundo\nsecond line"` for peer `bob` and ciphertext `"nip44:dm-001"`, and the filesystem encryption store is reopened at the same directory, **Then** looking up ciphertext `"nip44:dm-001"` as `alice` with peer `bob` returns `"hola mundo\nsecond line"`. *(Maps to `FR-001`, `FR-004`)*

---

### User Story 3 - Isolate cached plaintexts by reader, peer, and ciphertext (Priority: P1)

Multiple accounts on the same device, multiple conversation peers, self-encrypted payloads (`reader == peer`, such as private NIP-51 lists), and distinct ciphertexts share one store directory without leaking or colliding with each other's cached plaintexts.

**Why this priority**: A public event carrying encrypted content (such as a private mute list) can be passed to decrypt by another account on the same device; keying by `(reader, peer, ciphertext)` prevents cross-account leakage while keeping a single hashed `.raw` file per entry.

**Independent Test**: Record a payload for `(alice, bob, cipher)` and verify misses for `(carol, bob, cipher)`, `(alice, carol, cipher)`, and `(alice, bob, other_cipher)`; record independent plaintexts for different readers/peers/ciphertexts and verify each reads back its own value; record a self-encrypted payload `(alice, alice, list_cipher)` and verify `bob` misses.

**Acceptance Scenarios** (`crates/encryption-store/fs/tests/features/entry_isolation.feature`):

1. **Given** a fresh filesystem encryption store at an uncreated directory, **When** `alice` records plaintext `"alice secret"` for peer `bob` and ciphertext `"nip44:shared-cipher"`, **Then** looking up ciphertext `"nip44:shared-cipher"` as `carol` with peer `bob` misses; **When** `carol` records plaintext `"carol secret"` for peer `bob` and ciphertext `"nip44:shared-cipher"`, **Then** `alice` still reads `"alice secret"` and `carol` reads `"carol secret"`. *(Maps to `FR-003`)*
2. **Given** a fresh filesystem encryption store at an uncreated directory, **When** `alice` records plaintext `"from bob"` for peer `bob` and ciphertext `"nip44:msg-1"`, **Then** looking up ciphertext `"nip44:msg-1"` as `alice` with peer `carol` misses, and looking up ciphertext `"nip44:msg-2"` as `alice` with peer `bob` misses. *(Maps to `FR-003`)*
3. **Given** a fresh filesystem encryption store at an uncreated directory, **When** `alice` records plaintext `"[[\"p\",\"bob\"]]"` for peer `alice` and ciphertext `"nip44:mute-list"`, **Then** looking up ciphertext `"nip44:mute-list"` as `alice` with peer `alice` returns `"[[\"p\",\"bob\"]]"`, looking up ciphertext `"nip44:mute-list"` as `bob` with peer `alice` misses, and looking up ciphertext `"nip44:mute-list"` as `bob` with peer `bob` misses. *(Maps to `FR-001`, `FR-003`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Decrypt-once plaintext caching and cache miss)**: `FsEncryptionStore` MUST return `None` from `EncryptionStore::plaintext(reader, peer, ciphertext)` when no payload has been recorded for that triple, and after `EncryptionStore::record(reader, peer, ciphertext, plaintext)` MUST return `Some(plaintext)` on subsequent lookups for the same triple.
  - Verbatim quotes:
    > "like imagine if I want to make a DM app; if I need to decrypt all payloads for all the user messages every time the app runs the app will get increasingly slow; so I would want to, once a payload has been decrypted, have the possibility of decrypting it once, store the decrypted payload."
    *(2026-11-06 09:55 UTC, `digdig` `49962/transcript^718`, Claude archive `9417d933` line 758, `docs/EXPLICIT_REQUIREMENTS.md` L473)*
    > "so whatever fava.decrypt calls would ask \"is there a decrypted payload that hashes to X stored?\" if there is, we skip decrypting and retrieve the decrypted payload?"
    *(2026-11-06 10:10 UTC, `digdig` `49962/transcript^879`, Claude archive `9417d933` line 925)*

- **FR-002 (On-disk `<store-path>/<hash>.raw` layout and lazy directory creation)**: `FsEncryptionStore::new(directory)` MUST live as its own adapter crate under `crates/encryption-store/fs`, lazily create `directory` on the first `record(...)`, and store each decrypted payload as `<directory>/<hash>.raw` containing the exact raw plaintext bytes.
  - Verbatim quotes:
    > "ok, go ahead"
    > "add support for the encryption store with a simple fs adapter that simply stores in [store-path]/[encrypted-hash].raw the decrypted payloads -- KISS"
    *(2026-11-06 11:03 UTC, `digdig` `49962/transcript^962`, Claude archive `9417d933` line 1014, `docs/EXPLICIT_REQUIREMENTS.md` L485)*
    > "we'll have other adapters, so let's put the fava-encryption-store-fs in crates/encryption-store/ directory"
    *(2026-11-06 11:05 UTC, `digdig` `49962/transcript^983`, Claude archive `9417d933` line 1036, `docs/EXPLICIT_REQUIREMENTS.md` L487)*

- **FR-003 (Isolation across reader, peer, and ciphertext)**: `FsEncryptionStore` MUST key each `.raw` file by `(reader, peer, ciphertext)` (lowercase hex SHA-256 of `reader.as_bytes() || peer.as_bytes() || ciphertext.as_bytes()`) so different readers on the same device, different peers, and different ciphertexts never read or overwrite each other's cached plaintexts, and self-encrypted entries (`reader == peer`) work independently.
  - Provenance: Approved in the 2026-11-06 design outline (`9417d933` lines 919, 930, 1014 `"ok, go ahead"`, and line 1030 → line 1036 where the assistant explicitly confirmed the single-hash filename covers reader, peer, and ciphertext so a second account on the same device cannot read the first account's private mute list).

- **FR-004 (Persistence across store reopen)**: Plaintexts recorded by `FsEncryptionStore` MUST persist on disk in the configured directory and remain readable after constructing a new `FsEncryptionStore::new(directory)` pointing at the same path.
  - Verbatim quote:
    > "if I need to decrypt all payloads for all the user messages every time the app runs the app will get increasingly slow; so I would want to, once a payload has been decrypted, have the possibility of decrypting it once, store the decrypted payload."
    *(2026-11-06 09:55 UTC, `digdig` `49962/transcript^718`, Claude archive `9417d933` line 758)*

### Key Entities

- **`FsEncryptionStore`**: Filesystem-backed `EncryptionStore` holding a target `PathBuf` directory. Constructed via `FsEncryptionStore::new(directory)`.
- **Cache key `(reader, peer, ciphertext)`**: The reading account's `PublicKey`, the peer's `PublicKey` (equal to `reader` for self-encrypted content), and the ciphertext `&str`, hashed with SHA-256 into a 64-character lowercase hex stem for `<hash>.raw`.
- **`.raw` payload file**: Plain UTF-8 file at `<directory>/<hash>.raw` storing the decrypted plaintext verbatim.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-encryption-store-fs` or encoded in its BDD suite:

- **Storing decrypted payloads inside `fava-event-store` or mutating `Event::content`**: Superseded 2026-11-06 (`49962/transcript^890`, `^962`) in favor of a separate `EncryptionStore` with its own backing so apps can protect decrypted text independently from public event caches.
- **Crate name `fava-plaintext`**: Explicitly rejected 2026-11-06 (`49962/transcript^915`: `"fava-plaintext is a bad name"`).
- **Mandatory encryption at rest or biometric unlocking inside `fava-encryption-store-fs`**: Biometric/keychain protection belongs in separate adapters under `crates/encryption-store/<adapter>` (`49962/transcript^890`, `^983`); `fava-encryption-store-fs` stores raw plaintexts on disk (KISS, `49962/transcript^962`, consistent with `17539/transcript^12336`).
- **`fava.decrypt`, `fava.encrypt`, signer fallback, and `FavaBuilder::encryption_store` wiring**: Owned by `fava` (`docs/specs/fava.md` A51, A56) and `fava-signer` / `fava-signer-local`, not `fava-encryption-store-fs`.
- **`EncryptionStore` trait contract**: Owned by `fava-encryption-store`.
- **Decryption inside `fava-nip51` or other protocol crates**: Explicitly excluded 2026-11-06 (`49962/transcript^718`).

---

## Flagged Gaps & Agent-Chosen Details *(Not in BDD)*

### Known Defect / Flagged Gap (Plan `009`)

1. **Same-process `.partial` concurrent write race (`crates/encryption-store/fs/src/lib.rs:55-60`, tracked in `specs/009-fava-reactivity-and-facade-hygiene/spec.md` User Story 5 / FR-005)**:
   - *Current code*: `write()` writes to `path.with_extension(format!("{}.partial", std::process::id()))` (`<hash>.<pid>.partial`) and renames it to `<hash>.raw`.
   - *Gap*: Because the temp filename only includes the process ID (`pid`) and has no per-write sequence counter, two concurrent tasks or threads in the same process calling `record(...)` for the same `(reader, peer, ciphertext)` collide on `<hash>.<pid>.partial`. One writer can truncate or unlink the temp file while the other renames it, risking a truncated/empty `<hash>.raw` cached permanently on disk. In addition, if `std::fs::write` or `std::fs::rename` fails, the created `.partial` file is not removed.
   - *Planned fix (Plan `009`)*: Suffix temp files with `<pid>.<seq>.partial` using a process-wide `AtomicU64` and remove `&partial` on write/rename failure. Not implemented on this branch and not asserted in BDD until Plan `009` lands.

### Agent-Chosen Implementation Details *(Covered by Unit Tests / Docs, Not in BDD)*

1. **Temp-file-and-rename write path & silent I/O error drop (`docs/specs/fava.md` A51)**:
   - `record()` swallows `std::io::Result` errors (`let _ = write(...)`) so a failed write drops the cache entry and causes the next decryption to ask the signer again. Agent-designed in A51; Pablo did not specify error handling or temp-file rename mechanics.
2. **Unreadable or non-UTF-8 `.raw` files return `None`**:
   - `plaintext()` uses `std::fs::read_to_string(...).ok()`, treating I/O errors and invalid UTF-8 as cache misses. Agent default, not specified by Pablo.
3. **Overwrite semantics and lack of deletion/GC/eviction API**:
   - Calling `record()` again for the same `(reader, peer, ciphertext)` overwrites `<hash>.raw`; `EncryptionStore` exposes no delete, clear, or TTL/size limit. Follows Pablo's KISS direction for the fs adapter.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-004`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/encryption-store/fs/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, unlanded Plan `009` concurrency fixes, or out-of-crate responsibilities (`fava`, `fava-signer`, `fava-event-store`).
- **SC-003**: `fava-encryption-store-fs` depends only on `fava-encryption-store`, `fava-primitives`, and `sha2`, and cleans up all temporary directories created during BDD execution on drop.
- **SC-004**: `cargo test -p fava-encryption-store-fs --test bdd`, `rustfmt --edition 2024 --check crates/encryption-store/fs/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-encryption-store-fs --test bdd -- -D warnings` pass cleanly.
