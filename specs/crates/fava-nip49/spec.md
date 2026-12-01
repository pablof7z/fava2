# Feature Specification: `fava-nip49`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-nip49`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/boundaries.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-nip49` is the standalone NIP-49 password-encryption and decryption codec for Nostr private keys (`ncryptsec` Bech32 strings).

- **Owns**: Encrypting a 32-byte private key with a password into a NIP-49 version 2 `ncryptsec` Bech32 string and decrypting an `ncryptsec` string with a password back to the 32-byte private key (including NFKC password normalization, scrypt key derivation, XChaCha20-Poly1305 authenticated encryption with the key security byte as associated data, and `ncryptsec` Bech32 framing). Carries zero production dependencies on any other `fava-*` crate.
- **Does NOT own**:
  - Signing, key generation, secp256k1 private-key curve validation, or `LocalSigner` (`fava-signer-local` owns those and composes via `LocalSigner::try_from(fava_nip49::decrypt(ncryptsec, password)?)?`).
  - `nsec`, `npub`, `nevent`, `naddr`, or `nprofile` Bech32 encodings (`fava-nip19` owns all NIP-19 encodings).
  - NIP-04 or NIP-44 event-content encryption (`fava-signer`, `fava-signer-local`, and `fava` own those).
  - Private-key storage, keychain/biometric policies, or masked CLI/REPL password prompts (`examples/e2e/repl` owns `/account add-signer ncryptsec1...` password entry).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-28 20:16 & 22:53 | Claude `e818c1a1-a463-4012-8173-16fb56289f5a` (`docs/specs/product.md` L69, L96) | `nmp` | Bech32 encodings are outward-facing (for displaying to or receiving from users), never passed around internally. |
| 2026-08-12 11:37 | `digdig` `17541/transcript^10416` | `nmp` | The library provides primitives without dictating where or how an app stores sensitive key material. |
| 2026-08-26 12:52 & 2026-08-29 06:05 | Pi `01a03010`, `01a044cb` (`docs/specs/product.md` L461, L495) | `fava-old` | Always err on the side of validating less than over-validating; never add unsolicited security guardrails. |
| 2026-10-27 10:54 | `digdig` `48739/transcript^214` (`docs/specs/boundaries.md` L1221–1225) | `fava-new` | Public keys and private keys are hex, called `"private key"` (never `"secret"`); `nsec` and `npub` are Bech32. |
| 2026-10-27 12:40 | `digdig` `48731/transcript^6` (`docs/EXPLICIT_REQUIREMENTS.md` L392–400) | `fava-new` | Illustrated app workflow: decrypt `ncryptsec1...` with a password to build a `LocalSigner`, and encrypt the signer's private key with a password back to `ncryptsec`. |
| 2026-10-27 12:41 | `digdig` `48731/transcript^19` (`docs/EXPLICIT_REQUIREMENTS.md` L405) | `fava-new` | Answered `"implement"` to the agent's proposal for a standalone `fava-nip49` crate (`decrypt`/`encrypt`) composing with `LocalSigner` without cross-crate dependencies. |
| 2026-10-27 13:22 | `digdig` `48731/transcript^544` | `fava-new` | Requested `/account add-signer ncryptsc11...` with masked `Password: *****` entry in the E2E REPL (consumer integration outside `fava-nip49`). |
| 2026-10-28 10:14 | `digdig` `48791/transcript^342` (`docs/EXPLICIT_REQUIREMENTS.md` L689) | `fava-new` | Requested `LocalSigner::from(nip19::decode(<nsec>))` to also work with `LocalSigner::from(nip49::decrypt(<ncryptsec>, <password>))` (landed as `LocalSigner::try_from(...)` after agent explanation at `^407` and `continue!` at `^1525`). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo (including standard NIP-49 interoperability implied by implementing NIP-49) are encoded in the executable BDD suite (`crates/fava-nip49/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Decrypt a NIP-49 `ncryptsec` string with a password (Priority: P1)

A caller holding a standard NIP-49 `ncryptsec1...` string decrypts it with its password to recover the 32-byte private key, including interoperably decrypting `ncryptsec` strings produced by other NIP-49 implementations and passwords differing only by Unicode NFKC normalization.

**Why this priority**: Decrypting an existing `ncryptsec1...` with a password is the entry point of Pablo's illustrated app workflow and proves real NIP-49 wire interoperability.

**Independent Test**: Decrypt the official NIP-49 test vector with `"nostr"` and verify the exact 32-byte private key hex, and verify NFKC-equivalent Unicode passwords decrypt the same `ncryptsec`.

**Acceptance Scenarios** (`crates/fava-nip49/tests/features/ncryptsec_codec.feature`):

1. **Given** the official NIP-49 `ncryptsec` test vector, **When** it is decrypted with password `"nostr"`, **Then** decryption succeeds and the decrypted private key matches hex `"3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"`. *(Maps to `FR-001`)*
2. **Given** private key hex `"3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"`, **When** the private key is encrypted with the unnormalized NIP-49 Unicode password and the resulting `ncryptsec` is decrypted with its NFKC-normalized equivalent, **Then** decryption succeeds and returns the exact same 32-byte private key. *(Maps to `FR-001`, `FR-002`)*

---

### User Story 2 - Encrypt a private key with a password and reject wrong passwords (Priority: P1)

A caller encrypts a 32-byte private key with a password into an `ncryptsec1...` string, decrypts it back to the exact same private key with the matching password, and gets a decryption failure when supplying a wrong password.

**Why this priority**: Round-trip password protection and rejecting wrong passwords are the core export/import operations Pablo requested for `fava-nip49`.

**Independent Test**: Encrypt a known 32-byte private key with `"mypassword"` (using a fast test scrypt work factor), assert the output starts with `"ncryptsec1"`, decrypt it back with `"mypassword"` to the exact bytes, and assert decrypting with `"wrongpassword"` fails.

**Acceptance Scenarios** (`crates/fava-nip49/tests/features/ncryptsec_codec.feature`):

1. **Given** private key hex `"3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"`, **When** the private key is encrypted with password `"mypassword"`, **Then** encryption succeeds and the output starts with `"ncryptsec1"`; **When** that `ncryptsec` is decrypted with `"mypassword"`, **Then** decryption succeeds and returns the original private key hex. *(Maps to `FR-002`)*
2. **Given** private key hex `"3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"`, **When** the private key is encrypted with password `"mypassword"` and decrypted with password `"wrongpassword"`, **Then** decryption fails. *(Maps to `FR-002`)*

---

### User Story 3 - Compose `fava-nip49` with `LocalSigner` without crate coupling (Priority: P1)

An application exports a `LocalSigner`'s private key to an `ncryptsec1...` string with a password and constructs a `LocalSigner` directly from `fava_nip49::decrypt(ncryptsec, password)` via `LocalSigner::try_from(...)`, without `fava-nip49` depending on `fava-signer-local`.

**Why this priority**: Direct composition with `LocalSigner` is the exact workflow Pablo sketched on 2026-10-27 and refined on 2026-10-28 (`LocalSigner::try_from(fava_nip49::decrypt(...))`).

**Independent Test**: Generate a `LocalSigner`, encrypt `signer.private_key_bytes()` into `ncryptsec`, construct a new `LocalSigner` via `LocalSigner::try_from(fava_nip49::decrypt(...))`, and also import a `LocalSigner` directly from a pre-existing `ncryptsec` with a known key.

**Acceptance Scenarios** (`crates/fava-nip49/tests/features/local_signer_composition.feature`):

1. **Given** a generated `LocalSigner`, **When** its private key is encrypted with password `"mypassword"` and a `LocalSigner` is imported from the resulting `ncryptsec` with password `"mypassword"`, **Then** encryption and signer import both succeed, the encrypted text starts with `"ncryptsec1"`, and the imported `LocalSigner` holds the exact same private key as the original signer. *(Maps to `FR-003`)*
2. **Given** an existing `ncryptsec` for private key hex `"3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"` encrypted with password `"mypassword"`, **When** a `LocalSigner` is imported from that `ncryptsec` with password `"mypassword"`, **Then** signer import succeeds and the imported `LocalSigner`'s private key matches hex `"3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"`. *(Maps to `FR-001`, `FR-003`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Decrypt NIP-49 `ncryptsec` strings with a password)**: `fava-nip49` MUST decrypt a valid NIP-49 version 2 `ncryptsec` Bech32 string with the caller's password (applying NFKC normalization per NIP-49) and return the 32-byte private key, interoperating with standard NIP-49 test vectors.
  - Verbatim quotes:
    > "so an app would do what like
    >
    > let signer = LocalSigner::new(FavaNip49::decode(\"ncryptsec1....\", \"mypassword\"))
    >
    > and then
    >
    > FavaNip49::encode(signer.private_key, \"mypassword\")
    >
    > something like that?"
    *(2026-10-27 12:40 UTC, `digdig` `48731/transcript^6`, `docs/EXPLICIT_REQUIREMENTS.md` L392–400)*
    > "implement"
    *(2026-10-27 12:41 UTC, `digdig` `48731/transcript^19`, `docs/EXPLICIT_REQUIREMENTS.md` L405)*

- **FR-002 (Encrypt a 32-byte private key with a password into `ncryptsec` and fail on wrong passwords)**: `fava-nip49` MUST encrypt a 32-byte private key with a password into an `ncryptsec1...` Bech32 string that round-trips back to the original 32-byte private key under the same (or NFKC-equivalent) password and fails decryption under a wrong password.
  - Verbatim quotes:
    > "FavaNip49::encode(signer.private_key, \"mypassword\")"
    *(2026-10-27 12:40 UTC, `digdig` `48731/transcript^6`, `docs/EXPLICIT_REQUIREMENTS.md` L398)*
    > "implement"
    *(2026-10-27 12:41 UTC, `digdig` `48731/transcript^19`, `docs/EXPLICIT_REQUIREMENTS.md` L405)*

- **FR-003 (Compose with `LocalSigner` via raw 32-byte private keys without cross-crate coupling)**: `fava-nip49` MUST accept and return raw 32-byte private keys (`[u8; 32]`) with zero production dependency on `fava-signer-local`, so an app composes `LocalSigner::try_from(fava_nip49::decrypt(ncryptsec, password)?)?` and `fava_nip49::encrypt(signer.private_key_bytes(), password, ...)`.
  - Verbatim quotes:
    > "can we do LocalSigner::from(nip19::decode(\<nsec>)) so that it also works with LocalSigner::from(nip49::decrypt(\<ncryptsec>, \<password>)) ?"
    *(2026-10-28 10:14 UTC, `digdig` `48791/transcript^342`, `docs/EXPLICIT_REQUIREMENTS.md` L689)*
    > "public key is ALWAYS hex
    > secret key is ALWAYS hex (and should be called \"private key\", not \"secret\")"
    *(2026-10-27 10:54 UTC, `digdig` `48739/transcript^214`, `docs/specs/boundaries.md` L1221–1222)*

### Key Entities

- **Private key (`[u8; 32]`)**: Raw 32-byte Nostr private key value exchanged between `fava-nip49` and callers such as `LocalSigner`.
- **`ncryptsec` string**: NIP-49 version 2 Bech32-encoded password-encrypted private key (`ncryptsec1...`).
- **`KeySecurity`**: NIP-49 key-handling classification byte stored in the `ncryptsec` payload and authenticated as associated data (`Insecure = 0`, `NotKnownInsecure = 1`, `Untracked = 2`).
- **`Error`**: Static-message error type (`fava_nip49::Error`) returned when encryption or decryption fails.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-nip49` or encoded in its BDD suite:

- **Illustrative type/method names (`FavaNip49::decode`, `FavaNip49::encode`, `LocalSigner::new(...)`, `options` struct)**: `48731/transcript^6` was explicitly illustrative pseudocode; Pablo approved the agent's `fava_nip49::decrypt` / `fava_nip49::encrypt` proposal at `48731/transcript^19` and later referenced `nip49::decrypt` at `48791/transcript^342`. The `options` struct shown in `48731/transcript^13` was dropped in favor of explicit `log_n` and `KeySecurity` arguments before landing.
- **Direct coupling to `fava-signer-local` or `fava-nip19`**: `fava-nip49` has zero `fava-*` production dependencies (`fava-signer-local` is a dev-dependency solely for composition tests). `LocalSigner` validation and signing stay in `fava-signer-local`.
- **E2E REPL `/account add-signer ncryptsec1...` masked password prompt**: Requested at `48731/transcript^544`, owned by `examples/e2e/repl`, not `fava-nip49`.
- **Private-key persistence / keychain / biometric storage policies**: Ruled out of library core on 2026-08-12 (`17541/transcript^10416`); apps decide where and how to store encrypted keys.
- **Custom work-factor minimums/maximums, password-strength rules, or secp256k1 curve validation inside `fava-nip49`**: Excluded under Pablo's "don't over-validate" and "no unsolicited security guardrails" rulings (`docs/specs/product.md` L461, L495).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-nip49/src/lib.rs` and are covered by unit tests (`crates/fava-nip49/src/tests.rs`), **not** by BDD, because they were designed by agents in `docs/specs/nip49.md` (`A2`–`A9`) rather than specified by Pablo:

1. **Positional `log_n` and `KeySecurity` parameters vs defaults / options struct (`docs/specs/nip49.md` A2)**:
   - *Current code*: `encrypt(private_key: [u8; 32], password: &str, log_n: u8, key_security: KeySecurity)` requires callers to pass explicit `log_n` and `KeySecurity` every time, with no default work factor and no options struct. `decrypt` returns only `[u8; 32]` and does not return the stored `KeySecurity` byte or `log_n`.
   - *Provenance*: Chosen by the Opus API reviewer during `48731/transcript^146` after Pablo said `"implement"` to a sketch that had `options` (`^13`).
   - *Open question for Pablo*: Is requiring explicit `(log_n, key_security)` on every `encrypt` call and omitting `KeySecurity` from `decrypt`'s return value the desired ergonomics, or should `decrypt` also surface `KeySecurity`?
2. **Accepting unknown key security bytes (`3..=255`) on decrypt (`docs/specs/nip49.md` A3)**:
   - *Current code*: `decrypt` authenticates whatever byte is stored in the payload as AAD and succeeds even if the byte is outside `0..=2` (e.g. `200`).
   - *Provenance*: Agent-chosen in `docs/specs/nip49.md` A3 and unit-tested in `an_unknown_security_byte_decrypts_when_it_authenticates`.
3. **Low-level Bech32 and binary envelope rejections (`docs/specs/nip49.md` A4, A5, A7, A8)**:
   - *Current code*: Rejects Bech32m checksums, non-canonical Bech32 padding, mixed-case text, non-`ncryptsec` HRP, payload length != 91, version != 2, scrypt library parameter errors (`log_n >= 64`), and tampered salt/nonce/security-byte/ciphertext/tag; maps wrong password and any authenticated-payload tampering to one shared `Error("password is wrong or ncryptsec was modified")`, while accepting uppercase `NCRYPTSEC1...` case-insensitively.
   - *Provenance*: Standard NIP-49 / BIP-173 format and error-shape decisions specified by agents in `docs/specs/nip49.md` A4–A8 and thoroughly unit-tested in `crates/fava-nip49/src/tests.rs`.
4. **Raw 32-byte values without secp256k1 curve check (`docs/specs/nip49.md` A6)**:
   - *Current code*: `encrypt` and `decrypt` accept arbitrary 32-byte arrays including `[0u8; 32]` and `[0xff; 32]`; curve validation happens in `LocalSigner::try_from`.
   - *Provenance*: Agent-chosen in `docs/specs/nip49.md` A6 (consistent with `48791/transcript^407` and SRP).
5. **Memory erasure (`zeroize`) of password and key buffers (`docs/specs/nip49.md` A9)**:
   - *Current code*: Makes no memory-erasure guarantee and adds no `zeroize` wiping on internal password, derived key, or plaintext buffers.
   - *Provenance*: Explicitly deferred by agents in `docs/specs/nip49.md` A9 and flagged in `docs/notes/nmp-audit/crates/nmp-local-signer.md` as an owner call pending Pablo's sign-off.
   - *Open question for Pablo*: Should `fava-nip49` wipe internal temporary buffers (`password`, derived scrypt key, decrypted `plaintext`) with `zeroize` (already in `Cargo.lock`) to follow NIP-49's recommendation, or keep A9 as-is?

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-003`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-nip49/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, low-level wire-format unit tests, or out-of-crate responsibilities.
- **SC-003**: `fava-nip49` retains zero production dependencies on any other `fava-*` crate (`fava-signer-local` remains dev-only).
- **SC-004**: Both Cargo (`cargo test -p fava-nip49 --test bdd`, `cargo test -p fava-nip49`) and Bazel (`//crates/fava-nip49:bdd`) targets are wired cleanly and pass.
