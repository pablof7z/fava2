# Feature Specification: `fava-signer`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-signer`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus verbatim user entries in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/signer.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-signer` defines the single signing and encryption contract that every signer implementation (`fava-signer-local`, future remote/hardware/extension signers) and every caller (`fava`, `fava-scope`, `fava-publications`, `fava-event-builder` drafts) share.

- **Owns**:
  - The `Signer` trait (`public_key`, asynchronous backend `signature(&Event) -> SignerFuture<Signature>`, optional `nip04()` and `nip44()` parts, provided `sign(draft)` returning a signed `Event` without re-checking the signer's signature, provided `decrypt(peer, ciphertext)` auto-detecting NIP-04 vs NIP-44) and `Arc<S>` forwarding.
  - The `Encryption` trait (`encrypt` and `decrypt` returning `SignerFuture<String>`) and structural capability discovery via `Option<&dyn Encryption>`.
  - `impl Encryptor for dyn Signer` so `fava-event-builder`'s `EventBuilderExt::encrypt` writes NIP-44 from the signer's key (upgrading NIP-04 payloads on save).
  - `peer(&Event, reader)` to identify the other party of an event's encrypted content.
  - Shared error types (`SignerError`, `SignError`, `EncryptionError`) and `SignerFuture<T>` (plus optional `uniffi` `AnySigner` projection).
- **Does NOT own**:
  - Any concrete signer implementation, private-key storage, BIP-340 signing, or NIP-04/NIP-44 cipher code (`fava-signer-local` owns the in-process private-key signer and its ciphers; remote/NIP-46 signers are parked and will live in their own crates).
  - Any account/signer registry, "current account" state, availability polling, signing scheduler, or account persistence (`fava-accounts` was deleted; apps hold signers and pass them to `fava-scope` and `fava`).
  - Scope/publication signer selection or read-only sessions (`fava-scope`, `fava-publications`, and `fava` own choosing which signer acts and surfacing `NoSigner` / `SignerUnavailable`).
  - Decrypted-payload caching (`fava` and `fava-encryption-store` own caching around `fava.decrypt` / `fava.encrypt`).
  - Bech32 `npub`/`nsec` encoding (`fava-nip19` owns Bech32; `fava-signer` uses `fava-primitives::PublicKey`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-28 20:16 | `e818c1a1-a463-4012-8173-16fb56289f5a` (`docs/specs/signer.md` L25) | `nmp` | Internal signer/account identities are `PublicKey`, never Bech32 `npub`. |
| 2026-08-12 09:35 | `digdig` `17599/transcript^288` (`019ff524-d366-7402-9195-71d530f8ebb8`) | `nmp` | Support reading both NIP-04 and NIP-44, and upgrade NIP-04 events to NIP-44 on save; payload encryption is a reusable primitive beyond lists. |
| 2026-08-12 11:37 | `019ff067-4650-7720-9526-4a9bb2c3e9b7` (`docs/specs/signer.md` L53) | `nmp` | Architect signers assuming signatures are asynchronous and can take real time. |
| 2026-08-13 16:16 | `digdig` `17539/transcript^22858` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | Operations needing encryption on a signer that lacks encryption support reject immediately. |
| 2026-08-19 21:01 | `digdig` `19589/transcript^558` (`01a0198b-ac01-7fa8-97ba-e365c60af4b0`) | `nmp` | One way of signing, religiously exposed as a primitive. |
| 2026-09-03 07:45 | `digdig` `1284/transcript^1596` (`6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`) | `fava-old` | Different types of signers each live in their own crate; signers can take time or be temporarily unavailable. |
| 2026-09-07 08:58 | `digdig` `1165/transcript^302` (`01a07702-4d7e-749b-8a2d-d4933d976e56`) | `fava-new` | Signers can have unavailable parts (e.g., no NIP-44), so capability checks like `.can_<x>?` are needed. |
| 2026-09-24 08:25 | `digdig` `131/transcript^695` (`79136afc-dd51-4119-a299-5ab0699429c6`) | `fava-new` | Signer encryption and NIP-46 parked (encryption unparked 2026-11-02; NIP-46 stays parked). |
| 2026-10-02 10:23 | `digdig` `1128/transcript^909` | `fava-new` | Signing happens at the signer level; delete the signing scheduler and availability-polling machinery. |
| 2026-10-10 09:31 | `digdig` `2716/transcript^1221` (`01a11608-2203-76b7-adb6-4872f2b835b2`) | `fava-new` | Never verify our own signer's signature; err on the side of not adding cross-boundary checks. |
| 2026-10-14 09:29–09:31 | Pad `c-720f36` & `digdig` `2716/transcript^3129` | `fava-new` | Signers return the signature exclusively; attach it directly to the event without verifying event id or signature. |
| 2026-10-23 10:01 | `digdig` `48262/transcript^6251` | `fava-new` | Confirm one single asynchronous signing operation. |
| 2026-10-28 10:44–12:14 | `digdig` `48791/transcript^428`, `^676` (`01a181ef-db13-7233-8deb-49cbf0a40588`) | `fava-new` | `Signer` itself accepts `EventBuilder` directly (`signer.sign(event_builder).await?`), and `signer.sign(event)` may wipe author, creation time, id, and signature to derive a fresh event. |
| 2026-10-28 11:01–11:12 | `digdig` `48802/transcript^9`, `^148` | `fava-new` | **Supersedes `fava-accounts` registry**: signer objects always exist even if remote operations wait inside the signer; scopes receive signers directly; restored publications without a signer surface `"signer for x unavailable"`. |
| 2026-11-02 08:36–08:57 | `digdig` `48997/transcript^9`, `^192` (`7d04c8c2-9847-46b1-ab8c-cb7172c43e75`) | `fava-new` | Unparks signer encryption: add NIP-04/NIP-44 support to signers; confirm structural `Option<&dyn Encryption>` (`nip04()`, `nip44()`) as the capability check and confirm names `nip04`, `nip44`, `Encryption`, `SignerFuture`. |
| 2026-11-06 10:33–11:03 | `digdig` `49962/transcript^903`, `^931`, `^962` (`9417d933-227f-4a70-a9e7-fac540112da7`) | `fava-new` | Keep decryption logic out of `fava` and `fava-nip51`: `fava-signer` owns NIP-04/NIP-44 auto-detection (`Signer::decrypt`), `peer(&event, reader)`, and `Encryptor` for `EventBuilderExt::encrypt(&signer)` (writing NIP-44). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described or confirmed by Pablo are encoded in the executable BDD suite (`crates/fava-signer/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario using deterministic in-test stub `Signer` and `Encryption` implementations.

### User Story 1 - Sign drafts and events asynchronously without re-verifying the signer's signature (Priority: P1)

A caller signs an `EventBuilder` or derives a freshly signed event from an existing `Event` through `Signer::sign`, or obtains a raw `Signature` for a fixed event through `Signer::signature` (directly or through `Arc<dyn Signer>`). The signer's returned signature is attached directly without re-verifying it, invalid drafts fail with `SignError::Build` without calling `signature`, and signer refusals surface as `SignError::Signer`.

**Why this priority**: One asynchronous signing primitive that trusts our own signer's signature is the foundational contract shared by `fava-signer-local`, `fava-scope`, `fava-publications`, and `fava`.

**Independent Test**: Run stub `Signer` implementations (fixed arbitrary signature, refusing signer, shared `Arc<dyn Signer>`) through `Signer::sign` and `Signer::signature` and assert event fields, call counts, direct signature attachment, and error variants.

**Acceptance Scenarios** (`crates/fava-signer/tests/features/signing.feature`):

1. **Given** a signer for `alice` returning a fixed arbitrary signature, **When** `alice` signs a draft of kind `1` with content `"hello"` and creation time `1000`, **Then** signing succeeds, the signed event has author `alice`, kind `1`, content `"hello"`, creation time `1000`, and that exact fixed signature attached without verification, and `signature` was called `1` time. *(Maps to `FR-001`, `FR-002`, `FR-003`)*
2. **Given** an existing event of kind `7` by `bob` at creation time `1000` with content `"+"` and tag `["t", "nostr"]` and a signer for `alice`, **When** `alice` signs that existing event, **Then** signing succeeds and produces a fresh event authored by `alice` with kind `7`, content `"+"`, tag `["t", "nostr"]`, a different id and creation time from the existing event, and `alice`'s fixed signature. *(Maps to `FR-002`)*
3. **Given** an existing event of kind `1` by `alice` at creation time `1000` with content `"fixed"` and a signer for `alice` accessed as a shared `Arc<dyn Signer>`, **When** `signature` is called on that existing event, **Then** the call succeeds and returns `alice`'s fixed signature without altering the event, and `signature` was called `1` time. *(Maps to `FR-001`, `FR-003`)*
4. **Given** a signer for `alice`, **When** `alice` signs an empty draft with no kind, **Then** signing fails with a missing-kind build error and `signature` was called `0` times. *(Maps to `FR-002`)*
5. **Given** a refusing signer for `alice` with message `"declined"`, **When** `alice` signs a draft of kind `1` with content `"hello"`, **Then** signing fails with signer error `"declined"`. *(Maps to `FR-001`, `FR-002`)*

---

### User Story 2 - Discover encryption capabilities structurally and auto-detect NIP-04 vs NIP-44 on decrypt (Priority: P1)

A caller checks whether a signer supports NIP-04 or NIP-44 via `signer.nip04()` and `signer.nip44()` (`Option<&dyn Encryption>`), and decrypts incoming ciphertext via `Signer::decrypt(peer, ciphertext)` which dispatches `?iv=` payloads to NIP-04 and all other payloads to NIP-44, refusing immediately with `EncryptionError::NoEncryption` when the required part is absent.

**Why this priority**: Pablo explicitly chose `Option<&dyn Encryption>` over separate `can_*` methods so capability check and operation cannot disagree, and required automatic NIP-04/NIP-44 decryption support with immediate refusal when a signer lacks encryption.

**Independent Test**: Construct stub signers with no encryption, NIP-44 only, NIP-04 only, both schemes, and a refusing encryption part, verify `nip04().is_some()` / `nip44().is_some()` (including through `Arc<dyn Signer>`), and run `Signer::decrypt` on `?iv=` and non-`?iv=` ciphertexts.

**Acceptance Scenarios** (`crates/fava-signer/tests/features/encryption_capabilities.feature`):

1. **Given** a signer for `alice` with no encryption, **Then** the signer reports no NIP-04 capability and no NIP-44 capability. *(Maps to `FR-004`)*
2. **Given** a signer for `alice` with only NIP-44 encryption accessed as `Arc<dyn Signer>`, **Then** the signer reports no NIP-04 capability and reports NIP-44 capability. *(Maps to `FR-004`)*
3. **Given** a signer for `alice` with both NIP-04 and NIP-44 encryption, **When** `alice` decrypts `"legacy-payload?iv=abc123"` from `bob`, **Then** decryption uses NIP-04 for peer `bob`; **When** `alice` decrypts `"v2-base64-payload"` from `bob`, **Then** decryption uses NIP-44 for peer `bob`. *(Maps to `FR-005`)*
4. **Given** a signer for `alice` with only NIP-44 encryption, **When** `alice` decrypts `"legacy-payload?iv=abc123"` from `bob`, **Then** decryption fails immediately with `NoEncryption`; **Given** a signer for `alice` with only NIP-04 encryption, **When** `alice` decrypts `"v2-base64-payload"` from `bob`, **Then** decryption fails immediately with `NoEncryption`. *(Maps to `FR-004`, `FR-005`)*
5. **Given** a signer for `alice` whose encryption refuses with `"bad ciphertext"`, **When** `alice` decrypts `"v2-base64-payload"` from `bob`, **Then** decryption fails with signer error `"bad ciphertext"`. *(Maps to `FR-005`)*

---

### User Story 3 - Extract the encryption peer and encrypt drafts with NIP-44 (upgrading legacy NIP-04 payloads) (Priority: P1)

A caller extracts the peer public key of an encrypted event with `fava_signer::peer(&event, reader)` (author when another party wrote it, first `p` tag for a sent message, or self for own replaceable/addressable lists and notes to self), encrypts pending draft content through `EventBuilderExt::encrypt(&signer)` which always writes NIP-44 (refusing immediately if NIP-44 is absent even when NIP-04 is present), and upgrades decrypted NIP-04 payloads to NIP-44 on save.

**Why this priority**: Moving peer resolution, NIP-04/NIP-44 detection, and NIP-44 draft encryption into `fava-signer` keeps `fava` and `fava-nip51` free of crypto policy and delivers Pablo's requirement to read both NIP-04 and NIP-44 while upgrading saved events to NIP-44.

**Independent Test**: Run `fava_signer::peer` on received DMs, sent DMs, notes to self, and own replaceable/addressable lists with public `p` tags; run `EventBuilderExt::encrypt(&signer)` with `Encrypted::to` and `Encrypted::to_self` against full and NIP-04-only signers; run a NIP-04 decrypt followed by a NIP-44 draft re-encrypt.

**Acceptance Scenarios** (`crates/fava-signer/tests/features/peer_and_draft_encryption.feature`):

1. **Given** an existing event of kind `4` by `bob` with tag `["p", "{alice}"]`, **When** the peer is extracted for reader `alice`, **Then** the peer is `bob`. *(Maps to `FR-006`)*
2. **Given** an existing event of kind `4` by `alice` with tag `["p", "{bob}"]`, **When** the peer is extracted for reader `alice`, **Then** the peer is `bob`; **Given** an existing event of kind `4` by `alice` with no tags, **When** the peer is extracted for reader `alice`, **Then** the peer is `alice`. *(Maps to `FR-006`)*
3. **Given** an existing event of kind `10000` by `alice` with tag `["p", "{bob}"]`, **When** the peer is extracted for reader `alice`, **Then** the peer is `alice`; **Given** an existing event of kind `30000` by `alice` with tags `["d", "mutes"]` and `["p", "{bob}"]`, **When** the peer is extracted for reader `alice`, **Then** the peer is `alice`. *(Maps to `FR-006`)*
4. **Given** a signer for `alice` with both NIP-04 and NIP-44 encryption, **When** a draft of kind `4` with pending content `"hello bob"` encrypted to `bob` is encrypted with `alice`'s signer, **Then** draft encryption writes NIP-44 for peer `bob` and sets author `alice`; **When** a draft of kind `10000` with pending content `"private-list"` encrypted to self is encrypted with `alice`'s signer, **Then** draft encryption writes NIP-44 for peer `alice`. *(Maps to `FR-007`)*
5. **Given** a signer for `alice` with only NIP-04 encryption, **When** a draft of kind `10000` with pending self-encrypted content `"secret"` is encrypted with `alice`'s signer, **Then** draft encryption fails immediately with `NoEncryption`. *(Maps to `FR-004`, `FR-007`)*
6. **Given** a signer for `alice` with both NIP-04 and NIP-44 encryption and an existing event of kind `10000` by `alice` with NIP-04 content `"old-secret?iv=iv123"` and public tag `["p", "{bob}"]`, **When** `alice` extracts the peer, decrypts the event, and encrypts a replacement draft of kind `10000` with that plaintext to self, **Then** the original content was decrypted via NIP-04 for peer `alice` and the replacement draft was encrypted via NIP-44 for peer `alice`. *(Maps to `FR-005`, `FR-006`, `FR-007`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Single async `Signer` trait, signature-only backend, `Arc<dyn Signer>` forwarding)**: `fava-signer` MUST define one asynchronous `Signer` trait whose identity is a `fava-primitives::PublicKey` (never Bech32 `npub`), whose backend `signature(&Event)` returns `SignerFuture<Signature>` (only the signature or a `SignerError`), with no blocking duplicate and no registry/scheduler; `Arc<S>` MUST forward all `Signer` methods so shared trait objects behave identically to concrete signers.
  - Verbatim quotes:
    > "there can be different types of signers, each in their own crate, signers can take time to answer or they might be temporarily unavailable"
    *(2026-09-03 07:45 UTC, `digdig` `1284/transcript^1596`)*
    > "return the signature string, exclusively. Signers return signtures. that's it."
    *(2026-10-14 09:31 UTC, `digdig` `2716/transcript^3129`, `docs/EXPLICIT_REQUIREMENTS.md` L584)*
    > "Yes, one async signing operation; we might revisit this in the future but for now a single async signing."
    *(2026-10-23 10:01 UTC, `digdig` `48262/transcript^6251`)*
    > "a signer can be created (could be a local (always available) signer, or a remote (might not be available right now) signer), regardless, the signer object is always available, even if actual operations from the signer are not immediately available"
    *(2026-10-28 11:01 UTC, `digdig` `48802/transcript^9`, `docs/EXPLICIT_REQUIREMENTS.md` L658–660)*

- **FR-002 (`Signer::sign` finalizes `EventBuilder` or derives a fresh event from `Event`)**: `Signer::sign(draft: impl Into<EventBuilder>)` MUST finalize an `EventBuilder` as `public_key()` (preserving explicit draft fields), or convert an `Event` / `&Event` into a fresh draft (clearing author, creation time, id, and signature while preserving kind, tags, and content), fail with `SignError::Build` without calling `signature` if finalization fails, and surface signer refusals as `SignError::Signer`.
  - Verbatim quotes:
    > "what if we also make the signer itself accept a fava-event-builder, it could end up as
    > let signer = LocalSigner::from_nsec(\"nsec1...\")?;
    > let event_builder = EventBuilder::new().kind(1).content('hello')
    > let event = signer.sign(event_builder).await?"
    *(2026-10-28 10:44 UTC, `digdig` `48791/transcript^428`, `docs/EXPLICIT_REQUIREMENTS.md` L693)*
    > "that's fine signer.sign(event) can wipe those fields"
    *(2026-10-28 12:14 UTC, `digdig` `48791/transcript^676`, `docs/EXPLICIT_REQUIREMENTS.md` L683)*

- **FR-003 (Own signer's signature is attached directly without verification)**: `Signer::sign` MUST attach the `Signature` returned by `signature(&event)` directly to `event.sig` without verifying the signature or re-validating the event id.
  - Verbatim quotes:
    > "no, our own signer's signature shouldn't be checked! you keep trying to add WAY more pre-emptive checks across boundaries that needed! you should ALWAYS default to LESS checks, err on the side of NOT checking things rather than on pre-emptive checking/validating things."
    *(2026-10-10 09:31 UTC, `digdig` `2716/transcript^1221`, `docs/EXPLICIT_REQUIREMENTS.md` L648–650)*
    > "it doesn't need to compare anything! that's not the role of accounts! doesnt need to verify the returned body, verify id nor signature! simply get the fucking signature and put it in the fucking event."
    *(2026-10-14 09:29 UTC, Pad `c-720f36`, `docs/EXPLICIT_REQUIREMENTS.md` L588)*

- **FR-004 (Structural encryption capability check via `Option<&dyn Encryption>`)**: `Signer` MUST expose `nip04()` and `nip44()` returning `Option<&dyn Encryption>` (defaulting to `None`), acting as the capability check with no separate `can_*` methods, so operations needing an unavailable encryption part refuse immediately.
  - Verbatim quotes:
    > "if editing an event that has encrypted content and the app says \"add this encrypted tag to it\" and the signer has no encryption support fucking obviously we can reject immediately"
    *(2026-08-13 16:16 UTC, `digdig` `17539/transcript^22858`)*
    > "I'd say that all signers can have parts that are unavailable; for example some signers can't do nip44 encryption/decryption so some kind of \".can_\<x>?\" will need to be supported."
    *(2026-09-07 08:58 UTC, `digdig` `1165/transcript^302`)*
    > "we need to add nip04/nip44 encryption/decryption support to signers"
    *(2026-11-02 08:36 UTC, `digdig` `48997/transcript^9`, `docs/EXPLICIT_REQUIREMENTS.md` L698)*
    > "ok go with Option, names are fine"
    *(2026-11-02 08:57 UTC, `digdig` `48997/transcript^192`)*

- **FR-005 (NIP-04 / NIP-44 auto-detection on `Signer::decrypt`)**: `Signer::decrypt(peer, ciphertext)` MUST route ciphertexts containing `?iv=` to `nip04()` and all other ciphertexts to `nip44()`, returning `EncryptionError::NoEncryption` immediately when that part is absent and `EncryptionError::Signer` when the part refuses.
  - Verbatim quotes:
    > "existing events can be encrypted using nip04 or nip44 -- I believe both are supported; we should default to supporting both and upgrading any event we find into nip44 (i.e. if we find an old event that has nip04 encryption, when the user .save()s it it uses nip44 encryption)."
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`)*
    > "where would this code exist? like I would expect fava-core's fava.decrypt to not have a bunch of logic, right?"
    *(2026-11-06 10:33 UTC, `digdig` `49962/transcript^903`)*
    > "ok, go ahead"
    *(2026-11-06 11:03 UTC, `digdig` `49962/transcript^962`)*

- **FR-006 (Peer extraction via `fava_signer::peer`)**: `peer(&event, reader)` MUST return the event's author when `event.pubkey != reader`; when `event.pubkey == reader`, it MUST return `reader` for replaceable and addressable kinds (self-encrypted lists/settings), otherwise the first valid `p`-tag public key (sent messages), or `reader` if none is present.
  - Verbatim quotes:
    > "btw, adding/removing shouldn't decrypt anything; the list that comes in from() should be assumed to have the decrypted content right away; not sure how, but it shouldn't be up to high level order components like List to own decrypting their underlying payload"
    *(2026-11-06 09:55 UTC, Claude archive `9417d933` line 758, `docs/EXPLICIT_REQUIREMENTS.md` L471)*
    > "what does the even with the decrypted content look like? lets say for example a nip-04 encrypted kind:4 that has been received, decrypted."
    *(2026-11-06 10:08 UTC, `digdig` `49962/transcript^870`)*
    > "ok, go ahead"
    *(2026-11-06 11:03 UTC, `digdig` `49962/transcript^962`)*

- **FR-007 (NIP-44 draft encryption via `impl Encryptor for dyn Signer`)**: `dyn Signer` MUST implement `fava_event_builder::Encryptor` using `nip44()` exclusively (never NIP-04), encrypting to `peer.unwrap_or(self.public_key())`, returning `(self.public_key(), ciphertext)` so `EventBuilderExt::encrypt(&signer)` sets the draft's author and upgrades any re-saved NIP-04 payload to NIP-44, and failing immediately with `EncryptionError::NoEncryption` when `nip44()` is `None`.
  - Verbatim quotes:
    > "we should default to supporting both and upgrading any event we find into nip44 (i.e. if we find an old event that has nip04 encryption, when the user .save()s it it uses nip44 encryption)."
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`)*
    > "what if event builder supports encryption itself? ... event_builder.encrypt(signer).await? // encrypts and sets content"
    *(2026-11-06 10:56 UTC, `digdig` `49962/transcript^931`)*
    > "ok, go ahead"
    *(2026-11-06 11:03 UTC, `digdig` `49962/transcript^962`)*

### Key Entities

- **`Signer`**: Object-safe signing identity trait (`public_key`, `signature`, optional `nip04`/`nip44`, provided `sign` and `decrypt` for `Self: Sized`, forwarded for `Arc<S: Signer + ?Sized>`).
- **`Encryption`**: Trait for one encryption scheme (`encrypt`, `decrypt` returning `SignerFuture<String>`).
- **`SignerFuture<T>`**: `Pin<Box<dyn Future<Output = Result<T, SignerError>> + Send + 'static>>`.
- **`SignerError`**: Failure reported by a signer implementation.
- **`SignError`**: Shared signing error enum (`NoSigner`, `SignerUnavailable(PublicKey)`, `Signer(SignerError)`, `Build(BuildError)`). `NoSigner` and `SignerUnavailable` are constructed by `fava-scope`, `fava-publications`, and `fava`; `Signer::sign` produces `Build` and `Signer`.
- **`EncryptionError`**: Shared encryption error enum (`NoSigner`, `NoEncryption`, `Signer(SignerError)`). `NoSigner` is constructed by `fava`; `fava-signer` produces `NoEncryption` and `Signer`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-signer` or encoded in its BDD suite:

- **`fava-accounts` registry, current-account state, signer attachment/lookup, availability polling, and signing scheduler**: Explicitly removed as YAGNI on 2026-10-02 (`1128/transcript^909`) and 2026-10-28 (`48802/transcript^9`). Signers are passed directly to `fava-scope` and `fava`.
- **Separate `fava-sign` crate**: Suggested and withdrawn on 2026-09-10 (`docs/specs/signer.md` L386–391).
- **Session persistence callbacks / database-backed account storage (`fava-accounts-*` / redb)**: Rejected on 2026-09-06 (`docs/specs/signer.md` L314–325). Apps own account storage.
- **Separate `can_nip04()` / `can_nip44()` boolean capability methods**: Rejected in favor of structural `Option<&dyn Encryption>` on 2026-11-02 (`48997/transcript^192`).
- **Verification of our own signer's signature or event id**: Explicitly rejected on 2026-10-10 (`2716/transcript^1221`) and 2026-10-14 (Pad `c-720f36`).
- **Synchronous/blocking signing method alongside async signing**: Superseded by single async signing on 2026-10-23 (`48262/transcript^6251`).
- **NIP-46 remote signer implementation**: Parked on 2026-09-24 (`131/transcript^695`) and remains out of scope (will live in its own crate when built).
- **Concrete cryptographic algorithms (BIP-340, NIP-04 AES-CBC, NIP-44 v2 ChaCha20/HMAC)**: Owned by `fava-signer-local` (`docs/specs/signer.md` A13), not `fava-signer`.
- **Decrypted payload caching / `Remembering<S>` signer wrapper**: Explicitly rejected as "kinda hacky" on 2026-11-06 (`49962/transcript^915`); caching lives behind `fava.encrypt`/`fava.decrypt` via `fava-encryption-store`.
- **Bech32 `npub`/`nsec` methods or properties on `Signer`**: Rejected 2026-07-28 (`e818c1a1`) and 2026-11-06 (`49421/transcript^143`).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following details exist in `crates/fava-signer/src/lib.rs` and `docs/specs/signer.md` as agent-chosen refinements rather than explicitly authored user requirements:

1. **Concrete `S: Signer` cannot be passed directly to `EventBuilderExt::encrypt(&signer)`**:
   - *Current code*: `impl Encryptor for dyn Signer` works via `Arc<dyn Signer>` (or `&*signer as &dyn Signer`), whereas passing `&local_signer` directly does not satisfy `Encryptor` without coercion or `Arc<dyn Signer>` (due to Rust trait coherence with `fava::Fava`'s `Encryptor` impl).
   - *Provenance*: Agent design in `docs/specs/signer.md` A15 (`crates/fava-signer/src/lib.rs` L104). Pablo's pseudocode wrote `event_builder.encrypt(signer).await?` (`49962/transcript^931`).
2. **Skipping malformed `p` tags in `fava_signer::peer`**:
   - *Current code*: `peer(&event, reader)` scans all `p` tags and skips any whose content is not a valid 64-hex `PublicKey` before falling back to `reader` (`crates/fava-signer/src/lib.rs` L136–141, covered by unit test `the_peer_is_the_author_unless_the_reader_wrote_it`).
   - *Provenance*: Agent refinement in `docs/specs/signer.md` A14; Pablo did not specify behavior on invalid `p` tags.
3. **Replaceable/addressable kind-range refinement in `peer`**:
   - *Current code*: `is_replaceable(event.kind) || is_addressable(event.kind)` forces self-peer for own events (kinds `0`, `3`, `10000..20000`, `30000..40000`) so own mute/follow lists with public `p` tags decrypt against self.
   - *Provenance*: Agent refinement after Opus review (`docs/specs/signer.md` A14); core own-list self-decryption (`10000`, `30000`) is covered in BDD because Pablo explicitly required self-encrypted lists (`17599/transcript^288`) and moved peer logic here (`49962/transcript^962`), while edge cases like kind `0`/`3` with encrypted content were not explicitly asked for.
4. **Pubkey-mismatch check contract on `Signer::signature`**:
   - *Current code*: `Signer::signature` documents that implementors refuse an event whose `pubkey != self.public_key()`, and `fava-signer` itself does not enforce or repeat that check (`docs/specs/signer.md` A3).
   - *Provenance*: Derived from the 2026-10-27 agent plan ("the `Signer` contract requires matching public keys, `LocalSigner` compares them") and kept in `fava-signer-local`, not in `fava-signer`.
5. **Exact error enum variant names and `Display` strings (`SignError`, `EncryptionError`, `SignerError`)**:
   - *Current code*: `SignError::{NoSigner, SignerUnavailable(PublicKey), Signer(SignerError), Build(BuildError)}` and `EncryptionError::{NoSigner, NoEncryption, Signer(SignerError)}`.
   - *Provenance*: Agent-designed in `docs/specs/signer.md` A5 and A15 (`SignerUnavailable` follows Pablo's 2026-10-28 `"signer for x unavailable"` wording in `48802/transcript^148`).
6. **UniFFI Swift projection (`AnySigner`, `SignError::description`)**:
   - *Current code*: Feature-gated under `uniffi` in `crates/fava-signer/src/uniffi.rs`.
   - *Provenance*: Agent Swift-binding design (`docs/specs/swift-bindings.md`); not exercised in the Rust BDD suite.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-007`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-signer/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, concrete cipher implementations, or out-of-crate responsibilities (`fava-signer-local`, `fava-scope`, `fava-publications`, `fava-encryption-store`).
- **SC-003**: `fava-signer` retains zero dependencies on concrete signers, runtimes, or stores, and the BDD suite uses only in-test stub `Signer`/`Encryption` implementations without adding Cargo dependencies.
- **SC-004**: `cargo test -p fava-signer --test bdd`, `rustfmt --edition 2024 --check crates/fava-signer/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-signer --test bdd -- -D warnings` pass cleanly, and `crates/fava-signer/BUILD.bazel` defines the matching `rust_test(name = "bdd", ...)` target.
