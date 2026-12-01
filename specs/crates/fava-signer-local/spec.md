# Feature Specification: `fava-signer-local`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-signer-local`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus verbatim user entries in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/signer.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-signer-local` provides `LocalSigner`, an in-process secp256k1 private-key implementation of `fava-signer::Signer` for applications that intentionally hold key material in memory.

- **Owns**:
  - Generating a random secp256k1 private key (`LocalSigner::generate()`) and exporting its raw 32 bytes (`private_key_bytes()`) so the application owns storage or re-encoding.
  - Constructing a `LocalSigner` from raw 32-byte private keys (`TryFrom<[u8; 32]>`, composing with `fava_nip49::decrypt`) or a decoded `Nip19::Nsec` (`TryFrom<Nip19>`), rejecting invalid scalars and non-`Nsec` NIP-19 entities.
  - Deriving the x-only Nostr `PublicKey` (`Signer::public_key()`).
  - Producing BIP-340 Schnorr signatures over finalized event IDs (`Signer::signature(&Event)`, refusing author mismatches) and supporting direct draft/event signing through `Signer::sign`.
  - Providing both NIP-04 and NIP-44 version 2 encryption/decryption parts (`Signer::nip04()`, `Signer::nip44()`) under the local private key's ECDH shared x coordinate, and working with `Signer::decrypt` auto-detection.
- **Does NOT own**:
  - The `Signer` and `Encryption` traits, `SignerFuture`, `SignerError`, `SignError`, `EncryptionError`, `fava_signer::peer`, or `impl Encryptor for dyn Signer` (`fava-signer` owns the signer contract and error types).
  - Bech32 `nsec`/`npub` encoding or decoding (`fava-nip19` owns all NIP-19 codecs) or NIP-49 `ncryptsec` password encryption (`fava-nip49` owns NIP-49).
  - Private-key persistence, keychain/biometric policies, account registries, current-account state, or scope/session selection (`fava-scope`, `fava`, and the application own those).
  - Remote or NIP-46 signers (each signer kind belongs in its own crate; NIP-46 remains parked).
  - Event construction (`fava-event-builder`), ingest signature verification (`fava-events`), plaintext caching (`fava-encryption-store*`), or NIP-04-to-NIP-44 upgrade policy (`fava` / callers).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns or verbatim user entries in `docs/EXPLICIT_REQUIREMENTS.md`:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-12 09:35 | `digdig` `17599/transcript^288` (`019ff524-d366-7402-9195-71d530f8ebb8`) | `nmp` | Default to supporting both NIP-04 and NIP-44 encryption/decryption as reusable primitives (upgrading to NIP-44 on save belongs to callers/lists). |
| 2026-08-12 11:37 | `digdig` `17541/transcript^10416` (`019ff067-4650-7720-9526-4a9bb2c3e9b7`) | `nmp` | Library must not overstep on how sensitive private-key material is stored; apps choose storage while the library provides primitives. |
| 2026-09-03 07:45 | Claude `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74` (`docs/specs/signer.md` L276) | `fava-new` | Different types of signers live in their own crates. |
| 2026-09-06 14:15–18:24 | Pi `01a0770e-b399-77cf-b8bc-16f98cb29cad` (`docs/specs/signer.md` L314–325) | `fava-new` | Removed database-backed account/session persistence; apps own saving and restoring keys. |
| 2026-09-07 08:58 | Pi `01a07702-4d7e-749b-8a2d-d4933d976e56` (`docs/specs/signer.md` L358) | `fava-new` | Signers can lack parts such as NIP-44 encryption, so per-capability checks (`.can_<x>?`) are needed. |
| 2026-10-10 09:31 | Pi `01a11608-2203-76b7-adb6-4872f2b835b2` (`docs/EXPLICIT_REQUIREMENTS.md` L648) | `fava-new` | Never re-check our own signer's produced signatures downstream; default to less checking across boundaries. |
| 2026-10-14 | `docs/EXPLICIT_REQUIREMENTS.md` L584 | `fava-new` | Backend signer primitive returns the signature exclusively (`Signers return signtures. that's it.`). |
| 2026-10-25 20:59 | `digdig` `48301/transcript^234` (`docs/EXPLICIT_REQUIREMENTS.md` L30) | `fava-new` | Tests use `fava-signer-local`; no separate `Keys` signing pathway in `fava-primitives` (`fava-signer-local` owns private-key generation and BIP-340 signing). |
| 2026-10-27 10:55 | `digdig` `48739/transcript^214` (`docs/specs/signer.md` L544–548) | `fava-new` | Public key and private key are always hex internally, called `"private key"` (not `"secret"`); `nsec` and `npub` are Bech32. |
| 2026-10-27 12:40–12:41 | `digdig` `48731/transcript^6`, `^19` (`docs/EXPLICIT_REQUIREMENTS.md` L392–405) | `fava-new` | App workflow composes `LocalSigner` with `fava-nip49` via private-key bytes (`decrypt` into `LocalSigner`, export private key to `encrypt`). |
| 2026-10-28 10:15–12:14 | `digdig` `48791/transcript^342`, `^428`, `^676`, `^1525` (`01a181ef-db13-7233-8deb-49cbf0a40588`) | `fava-new` | Composable `LocalSigner::try_from` for both `nip19::decode(<nsec>)` and `nip49::decrypt(<ncryptsec>, <password>)`; `signer.sign(draft)` accepts `EventBuilder` directly and may wipe `pubkey`/`created_at`/`id`/`sig` when signing an existing `Event`. |
| 2026-10-28 11:01 | `digdig` `48802/transcript^9` (`docs/EXPLICIT_REQUIREMENTS.md` L658–664) | `fava-new` | A local signer is an always-available signer object; scopes hold signers directly without an account registry. |
| 2026-11-02 08:36–08:57 | `digdig` `48997/transcript^9`, `^176`, `^192` (`7d04c8c2-9847-46b1-ab8c-cb7172c43e75`) | `fava-new` | Unparked NIP-04/NIP-44 encryption/decryption on signers; approved `Option<&dyn Encryption>` (`nip04()`/`nip44()`) as the capability check and `Encryption`/`SignerFuture` names. |
| 2026-11-05 & 2026-11-06 | `digdig` `50721/transcript^11`, `49421/transcript^143` | `fava-new` | `LocalSigner` exposes only its real methods (`public_key()`, `private_key_bytes()`, `sign()`, etc.), never invented `.npub`/`.nsec` fields. |
| 2026-11-06 10:33–11:03 | `digdig` `49962/transcript^903`, `^962` (`9417d933-227f-4a70-a9e7-fac540112da7`) | `fava-new` | `fava.decrypt` delegates without logic; NIP-04 vs NIP-44 detection lives on `Signer::decrypt`, calling the signer's `nip04()`/`nip44()` parts. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo (including standard BIP-340, NIP-04, and NIP-44 protocol interoperability implied by implementing them) are encoded in the executable BDD suite (`crates/fava-signer-local/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Generate, import, export, and derive keys with `LocalSigner` (Priority: P1)

An application generates a fresh random `LocalSigner`, exports its 32-byte private key for its own storage or NIP-49/NIP-19 encoding, imports an existing private key from raw 32 bytes or a decoded `Nip19::Nsec`, derives the standard BIP-340 x-only `PublicKey`, and rejects invalid private-key scalars or non-`Nsec` NIP-19 entities.

**Why this priority**: Key creation, composable import from `fava-nip19` / `fava-nip49`, raw-byte export, and deterministic public-key derivation are the foundation for every local-key workflow and test harness across `fava2`.

**Independent Test**: Generate a `LocalSigner`, round-trip its `private_key_bytes()` through `TryFrom<[u8; 32]>` and `Nip19::Nsec`, verify BIP-340 test vector 0 (private key `3`), and assert invalid keys (`[0u8; 32]`) and `Nip19::Npub` fail `try_from`.

**Acceptance Scenarios** (`crates/fava-signer-local/tests/features/key_lifecycle.feature`):

1. **Given** a generated local signer, **When** its private key bytes are exported and imported into a new local signer, **Then** importing succeeds, the imported signer derives the same public key as the generated signer, and it exports the same private key bytes. *(Maps to `FR-001`, `FR-002`)*
2. **Given** private key hex `"0000000000000000000000000000000000000000000000000000000000000003"`, **When** a local signer is constructed from those private key bytes, **Then** constructing the signer succeeds, its public key hex is `"f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9"`, and it exports the same private key hex. *(Maps to `FR-001`, `FR-002`)*
3. **Given** a generated local signer, **When** its private key is encoded as a NIP-19 `nsec`, decoded back, and passed to `LocalSigner::try_from`, **Then** constructing the signer succeeds and derives the same public key; **When** its public key is encoded as a NIP-19 `npub`, decoded back, and passed to `LocalSigner::try_from`, **Then** constructing the signer fails. *(Maps to `FR-001`)*
4. **Given** private key hex `"0000000000000000000000000000000000000000000000000000000000000000"`, **When** a local signer is constructed from those private key bytes, **Then** constructing the signer fails. *(Maps to `FR-001`)*

---

### User Story 2 - Sign drafts, existing events, and finalized events into valid BIP-340 events (Priority: P1)

A caller signs an `EventBuilder` directly via `signer.sign(draft)` to receive a verifying BIP-340 Nostr event authored by `signer.public_key()`, derives and signs a fresh event from an existing event via `signer.sign(&event)`, or requests only the BIP-340 signature over an already-finalized event's `id` via `signer.signature(&event)` while rejecting finalized events authored by another key.

**Why this priority**: Direct `EventBuilder` signing and backend `signature(&event)` are the primary signing paths Pablo requested for standalone use, `fava-publications`, and `Scoped::sign`.

**Independent Test**: Sign a fresh `EventBuilder`, re-sign an existing event authored by a different signer, request `signature(&event)` on a finalized unsigned event for both matching and mismatched authors, and check `event.verify()`.

**Acceptance Scenarios** (`crates/fava-signer-local/tests/features/signing.feature`):

1. **Given** a generated local signer named `alice`, **When** `alice` signs a draft of kind `1` with content `"hello nostr"`, **Then** signing succeeds, the signed event has author `alice`, kind `1`, and content `"hello nostr"`, and verifies as a valid BIP-340 Nostr event. *(Maps to `FR-003`)*
2. **Given** generated local signers `alice` and `bob` and an event of kind `7` with content `"+"` signed by `bob` at creation time `1000`, **When** `alice` signs that existing event directly, **Then** signing succeeds, the signed event has author `alice`, kind `7`, content `"+"`, a different id and creation time from the original event, and verifies as a valid BIP-340 Nostr event. *(Maps to `FR-003`)*
3. **Given** generated local signers `alice` and `bob` and a finalized unsigned event of kind `1` by `alice` with content `"fixed"` at creation time `1000`, **When** `alice` produces a signature for that finalized event, **Then** producing the signature succeeds and attaching it verifies as a valid BIP-340 Nostr event; **When** `bob` produces a signature for that finalized event, **Then** producing the signature fails with a pubkey mismatch error. *(Maps to `FR-004`)*

---

### User Story 3 - Encrypt and decrypt with NIP-04, NIP-44, and auto-detect decryption (Priority: P1)

A caller inspects `LocalSigner`'s encryption capabilities via `nip04()` and `nip44()` (`Option<&dyn Encryption>`), encrypts and decrypts payloads with a peer or to oneself under NIP-44 version 2, encrypts and decrypts with a peer under NIP-04 (`?iv=` format), and decrypts both NIP-04 and NIP-44 ciphertexts transparently through `Signer::decrypt`.

**Why this priority**: NIP-04/NIP-44 encryption on signers with `Option` capability discovery and automatic format detection is required by `fava.decrypt`, `fava.encrypt`, and encrypted NIP-51 lists.

**Independent Test**: Assert `nip04().is_some()` and `nip44().is_some()`, round-trip peer and self NIP-44 messages (and verify wrong-peer failure), round-trip NIP-04 messages with `?iv=`, and decrypt both formats through `Signer::decrypt`.

**Acceptance Scenarios** (`crates/fava-signer-local/tests/features/encryption.feature`):

1. **Given** a generated local signer named `alice`, **Then** `alice` exposes NIP-04 encryption support and NIP-44 encryption support. *(Maps to `FR-005`)*
2. **Given** generated local signers `alice` and `bob`, **When** `alice` encrypts `"hello nip44"` for `bob` with NIP-44, **Then** `bob` decrypts that ciphertext from `alice` with NIP-44 to `"hello nip44"`, and `alice` decrypting that ciphertext as self with NIP-44 fails; **When** `alice` encrypts `"private note"` for `alice` with NIP-44, **Then** `alice` decrypts that ciphertext from `alice` with NIP-44 to `"private note"`. *(Maps to `FR-005`)*
3. **Given** generated local signers `alice` and `bob`, **When** `alice` encrypts `"hello nip04"` for `bob` with NIP-04, **Then** the ciphertext contains `"?iv="` and `bob` decrypts that ciphertext from `alice` with NIP-04 to `"hello nip04"`. *(Maps to `FR-005`)*
4. **Given** generated local signers `alice` and `bob`, **When** `alice` encrypts `"legacy message"` for `bob` with NIP-04, **Then** `bob` auto-decrypts that ciphertext from `alice` to `"legacy message"`; **When** `alice` encrypts `"modern message"` for `bob` with NIP-44, **Then** `bob` auto-decrypts that ciphertext from `alice` to `"modern message"`. *(Maps to `FR-006`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Generate, export, and construct `LocalSigner` from `[u8; 32]` or `Nip19::Nsec`)**: `LocalSigner` MUST support `LocalSigner::generate()`, `private_key_bytes() -> [u8; 32]`, `TryFrom<[u8; 32]>`, and `TryFrom<Nip19>` (accepting `Nip19::Nsec` and rejecting non-`Nsec` entities and invalid secp256k1 private keys), leaving storage and Bech32/NIP-49 encoding to the caller and sibling crates.
  - Verbatim quotes:
    > "can we do LocalSigner::from(nip19::decode(\<nsec>)) so that it also works with LocalSigner::from(nip49::decrypt(\<ncryptsec>, \<password>)) ?"
    *(2026-10-28 10:15 UTC, `digdig` `48791/transcript^342`, `docs/EXPLICIT_REQUIREMENTS.md` L689; `TryFrom` confirmed via `continue!` at `^1525`)*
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
    > "NMP shouldn't overstep on how to store it (i.e. shouldn't require storing a private key in some very secure storage that might require biometrics or shit like that; it should be up to the developer to choose, we can provide some primitives, but we need to be careful not to overstep the bounds of what NMP should do and what it's not its responsibility)."
    *(2026-08-12 11:37 UTC, `digdig` `17541/transcript^10416`, `docs/specs/signer.md` L51)*
    > "a signer can be created (could be a local (always available) signer, or a remote (might not be available right now) signer), regardless, the signer object is always available, even if actual operations from the signer are not immediately available"
    *(2026-10-28 11:01 UTC, `digdig` `48802/transcript^9`, `docs/EXPLICIT_REQUIREMENTS.md` L658–661)*

- **FR-002 (Derive x-only `PublicKey` internally as hex/bytes, never Bech32)**: `LocalSigner` MUST derive its x-only Nostr `PublicKey` via `Signer::public_key()` using standard secp256k1/BIP-340 key derivation, keeping internal keys as typed hex/byte values rather than Bech32 `npub`/`nsec`.
  - Verbatim quotes:
    > "public key is ALWAYS hex
    > secret key is ALWAYS hex (and should be called \"private key\", not \"secret\")
    >
    > nsec => bech32 private key
    > npub => bech32 public key"
    *(2026-10-27 10:55 UTC, `digdig` `48739/transcript^214`, `docs/specs/signer.md` L544–548)*
    > "if I call .public_key() it should show me the public key... not some npub nor some object!"
    *(2026-11-05 14:24 UTC, `digdig` `50721/transcript^11`)*
    > "it shouldn't fucking invent a bunch of shit that's not in the fucking signer!"
    *(2026-11-06 20:53 UTC, `digdig` `49421/transcript^143`)*

- **FR-003 (Sign `EventBuilder` drafts and derive/sign existing events directly into valid BIP-340 events)**: Calling `Signer::sign(draft)` on `LocalSigner` MUST accept an `EventBuilder` (finalizing with `public_key()` and attaching a verifying BIP-340 Schnorr signature over `event.id`) and MUST accept an existing `&Event` to derive and sign a fresh event authored by `LocalSigner` (clearing original `pubkey`, `created_at`, `id`, and `sig` while keeping `kind`, `tags`, and `content`).
  - Verbatim quotes:
    > "what if we also make the signer itself accept a fava-event-builder, it could end up as
    >
    > let signer = LocalSigner::from_nsec(\"nsec1...\")?;
    > let event_builder = EventBuilder::new().kind(1).content('hello')
    > let event = signer.sign(event_builder).await?"
    *(2026-10-28 10:44 UTC, `digdig` `48791/transcript^428`, `docs/EXPLICIT_REQUIREMENTS.md` L693)*
    > "that's fine signer.sign(event) can wipe those fields"
    *(2026-10-28 12:14 UTC, `digdig` `48791/transcript^676`, `docs/EXPLICIT_REQUIREMENTS.md` L683)*
    > "tests should use fava-signer-local to sign their shit, yes. And introducing a different signing pathway via `Keys` is not good; things should always sign in the intended way via fava.sign(....)"
    *(2026-10-25 20:59 UTC, `digdig` `48301/transcript^234`, `docs/EXPLICIT_REQUIREMENTS.md` L30)*

- **FR-004 (Sign an already-finalized event's `id` and refuse mismatched authors)**: `LocalSigner::signature(&Event)` MUST return only a BIP-340 Schnorr `Signature` over `event.id` without recomputing or re-verifying the event, and MUST refuse any event whose `pubkey` does not equal `self.public_key()` with a `SignerError`.
  - Verbatim quotes:
    > "2. return the signature string, exclusively. Signers return signtures. that's it."
    *(2026-10-14, `docs/EXPLICIT_REQUIREMENTS.md` L584)*
    > "no, our own signer's signature shouldn't be checked! you keep trying to add WAY more pre-emptive checks across boundaries that needed! you should ALWAYS default to LESS checks, err on the side of NOT checking things rather than on pre-emptive checking/validating things"
    *(2026-10-10 09:31 UTC, Pi `01a11608-2203-76b7-adb6-4872f2b835b2`, `docs/EXPLICIT_REQUIREMENTS.md` L648)*
    > "A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context. Treat the plan as the source of user intent …"
    *(2026-10-27, `docs/EXPLICIT_REQUIREMENTS.md` L563–569: directed the signing plan requiring `LocalSigner` to match `event.pubkey` to its own `public_key()` and sign `event.id` as supplied)*

- **FR-005 (Provide NIP-04 and NIP-44 version 2 encryption/decryption parts via `Option`)**: `LocalSigner::nip04()` and `LocalSigner::nip44()` MUST both return `Some(&dyn Encryption)`, supporting peer and self encryption/decryption under the local key's ECDH shared secret for standard NIP-04 (`base64(ciphertext)?iv=base64(iv)`) and NIP-44 version 2.
  - Verbatim quotes:
    > "we need to add nip04/nip44 encryption/decryption support to signers"
    *(2026-11-02 08:36 UTC, `digdig` `48997/transcript^9`, `docs/EXPLICIT_REQUIREMENTS.md` L698)*
    > "ok go with Option, names are fine"
    *(2026-11-02 08:57 UTC, `digdig` `48997/transcript^192`, approving `Option<&dyn Encryption>`, `nip04`, `nip44`, `Encryption`, and `SignerFuture`)*
    > "existing events can be encrypted using nip04 or nip44 -- I believe both are supported; we should default to supporting both and upgrading any event we find into nip44"
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`, `docs/specs/signer.md` L30)*
    > "I'd say that all signers can have parts that are unavailable; for example some signers can't do nip44 encryption/decryption so some kind of \".can_<x>?\" will need to be supported."
    *(2026-09-07 08:58 UTC, Pi `01a07702-4d7e-749b-8a2d-d4933d976e56`, `docs/specs/signer.md` L358)*

- **FR-006 (Auto-detect NIP-04 vs NIP-44 on `Signer::decrypt`)**: Calling `Signer::decrypt(peer, ciphertext)` on `LocalSigner` MUST route `?iv=` ciphertexts to `LocalSigner`'s NIP-04 part and other ciphertexts to `LocalSigner`'s NIP-44 part so callers can read both formats seamlessly.
  - Verbatim quotes:
    > "where would this code exist? like I would expect fava-core's fava.decrypt to not have a bunch of logic, right?"
    *(2026-11-06 10:33 UTC, `digdig` `49962/transcript^903`)*
    > "ok, go ahead"
    *(2026-11-06 11:03 UTC, `digdig` `49962/transcript^962`, approving NIP-04/NIP-44 detection in `fava-signer` delegating to the signer's `nip04()`/`nip44()` parts)*

### Key Entities

- **`LocalSigner`**: Cloneable in-memory signer holding `Arc<Keypair>`, derived `PublicKey`, and private NIP-04 / NIP-44 encryption parts. Implements `fava_signer::Signer`, `TryFrom<[u8; 32]>`, and `TryFrom<Nip19>`.
- **`Error`**: Static-message error (`fava_signer_local::Error`) returned when constructing a `LocalSigner` from invalid private-key bytes or a non-`Nsec` `Nip19` value.
- **`Nip04` / `Nip44`** (private): Crate-private `fava_signer::Encryption` implementations sharing `Arc<Keypair>` for ECDH-based AES-256-CBC (NIP-04) and HKDF/ChaCha20/HMAC-SHA256 (NIP-44 v2).

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-signer-local` or encoded in its BDD suite:

- **`LocalSigner::from_nsec(...)`, `LocalSigner::from_private_key_bytes(...)`, `LocalSigner::new(...)` shortcuts**: Superseded on 2026-10-28 (`48791/transcript^342`, `^407`, `^1525`; `docs/specs/signer.md` A8) by `TryFrom<[u8; 32]>` and `TryFrom<Nip19>` under the one-way rule.
- **Calling private keys `"secret"` (`from_secret_bytes`, etc.)**: Rejected on 2026-10-27 (`48739/transcript^214`); always `"private key"`.
- **Bech32 methods or fields (`.npub`, `.nsec`) on `LocalSigner`**: Rejected 2026-07-28, 2026-10-27, 2026-11-05, and 2026-11-06 (`50721/transcript^11`, `49421/transcript^143`). `fava-nip19` owns all Bech32 conversions.
- **Separate `can_nip04()` / `can_nip44()` boolean checks**: Rejected on 2026-11-02 (`48997/transcript^192`) in favor of `Option<&dyn Encryption>` so check and operation cannot disagree.
- **Private-key persistence, keychain/biometric storage, or redb account storage**: Excluded on 2026-08-12 (`17541/transcript^10416`) and removed on 2026-09-06 (`docs/specs/signer.md` L314–325).
- **Separate `Keys` signing pathway or `nostr` crate dependency**: Rejected on 2026-10-25 (`48301/transcript^234`).
- **Remote / NIP-46 signer logic**: Parked (`docs/specs/signer.md` L452); each signer type lives in its own crate.
- **Re-hashing event IDs or re-verifying `LocalSigner`'s own signatures**: Excluded under the 2026-10-01 and 2026-10-10 minimal-checking rulings (`docs/specs/signer.md` L477–493).
- **Hand-rolled Schnorr/ChaCha20/HMAC/HKDF cryptography (`nmp-local-signer`'s `local_crypto.rs`)**: Rejected in favor of audited `secp256k1` + RustCrypto with zero `unsafe`.

---

## Flagged Gaps & Underdefined / Agent-Chosen Details *(Not in BDD)*

The following gaps and agent-chosen details are tracked separately from the user-requirement BDD suite:

1. **Missing `impl Encryptor for LocalSigner` (planned in Plan `009`)**:
   - *Current code*: `fava-signer` implements `fava_event_builder::Encryptor for dyn Signer`, not for `LocalSigner`. Passing `&local_signer` directly to `draft.encrypt(&local_signer).await` does not compile without manual `&local_signer as &dyn Signer` coercion.
   - *Tracking*: Scheduled in `specs/009-fava-reactivity-and-facade-hygiene/spec.md` (User Story 6 / `FR-006`) by promoting `fava-event-builder` to a normal dependency of `fava-signer-local` and implementing `Encryptor for LocalSigner`.
2. **Memory erasure (`zeroize`) of private-key and temporary crypto buffers (owner call)**:
   - *Current code*: `LocalSigner` holds `Arc<Keypair>` without a `Drop` wipe (`Keypair::non_secure_erase()`) and does not wrap temporary buffers (`shared_x`, `conversation_key`, `okm`, `padded`) in `Zeroizing`.
   - *Tracking*: Explicitly held out of Plan `009` and flagged in `docs/notes/nmp-audit/crates/nmp-local-signer.md` (#3) as an owner decision pending Pablo's sign-off (`zeroize 1.9.1` is already in `Cargo.lock`, ~30 LOC across `fava-signer-local` and `fava-nip49`, zero `unsafe`).
   - *Open question for Pablo*: Should `fava-signer-local` erase its `Keypair` on drop and zeroize ephemeral ECDH/HKDF/padding buffers, or stay without `zeroize`?
3. **Eager ECDH/HKDF/OS RNG before cheap framing checks (planned in Plan `009`)**:
   - *Current code*: `Nip04::decrypt`, `Nip44::encrypt`, and `Nip44::decrypt` compute `shared_x` (and `conversation_key` / `getrandom`) before validating `?iv=` framing, NIP-44 `1..=65535` plaintext length, or NIP-44 payload version/length/base64 framing.
   - *Tracking*: Scheduled in `specs/009-fava-reactivity-and-facade-hygiene/spec.md` (`FR-006`).
4. **`Debug` formatting uses `.finish()` instead of `.finish_non_exhaustive()` with no redaction test (planned in Plan `009`)**:
   - *Current code*: `Debug for LocalSigner` prints only `public_key` via `.finish()` (omitting key material) without a dedicated redaction test.
   - *Tracking*: Scheduled in `specs/009-fava-reactivity-and-facade-hygiene/spec.md` (`FR-006`) to switch to `.finish_non_exhaustive()` and lock in private-key redaction via unit test.
5. **Agent-chosen internal and wire-level details (covered by unit tests in `crates/fava-signer-local/src/tests.rs`)**:
   - Synchronous single-poll readiness (`std::future::ready`, no async runtime dependency in production).
   - Exact static error text in `fava_signer_local::Error` and `"pubkey mismatch: ..."` in `SignerError`.
   - Exhaustive NIP-44 v2 official test vectors (`src/vectors/nip44.vectors.json`: conversation keys, message keys, padded lengths, long messages, invalid lengths/MAC/padding/version), NIP-04 `openssl` vector and malformed base64/IV checks, and off-curve peer key (`[0xff; 32]`) rejection.
   - Swift UniFFI projection behind the optional `uniffi` Cargo feature (`crates/fava-signer-local/src/uniffi.rs`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-006`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-signer-local/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, low-level wire-vector unit tests, unapproved `zeroize` behavior, or out-of-crate responsibilities.
- **SC-003**: `fava-signer-local` carries zero runtime/network/storage dependencies and zero `unsafe` code, depending only on `fava-signer`, `fava-primitives`, `fava-nip19`, `secp256k1`, RustCrypto primitives, and optional UniFFI bindings.
- **SC-004**: Cargo (`cargo test -p fava-signer-local --test bdd`, `rustfmt --edition 2024 --check`, `cargo clippy --no-deps -p fava-signer-local --test bdd -- -D warnings`) passes cleanly and Bazel (`//crates/fava-signer-local:bdd`) is wired consistently with sibling crates.
