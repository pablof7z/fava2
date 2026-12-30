# fava-primitives

The values Nostr is made of: events, ids, keys, signatures, kinds, tags, timestamps, filters and
relay URLs, and the pure rules over them. fava2 owns these itself; no crate depends on the external
`nostr` crate. Who signs is in [fava-signer](signer.md); how events are stored and interpreted
is in [fava-event-store](event-store.md) and [fava-events](events.md); who owns what is in
[Boundaries](boundaries.md).

## Requested

> I think we should not use any of it and gain the flexibility of owning all of this without conversions -- plan it out

2026-10-25, current conversation; exact session and UTC time unavailable. About the external
`nostr` crate pinned at `=0.45.3`. This changes the earlier state in which every crate used its
types.

> signing should be an explicit .sign() action imo and event builder shouldn't be involved imo; it should be fava.sign(raw_event) and use the raw_event.pubkey to get the fava signer

2026-10-25, current conversation; exact session and UTC time unavailable. Answers the plan for the
owned `EventBuilder`. *Adjacent* (fava-signer): signing is one operation that takes an event.
The 2026-10-27 plan the user directed be implemented changes which signer: the scope's account, not
`raw_event.pubkey`; the 2026-10-28 ruling makes it the scope's signer ([fava-signer](signer.md#signers-belong-to-scopes)).

> don't call it .custom_created_at -- just .created_at(<val>)

2026-10-25, current conversation; exact session and UTC time unavailable.

> tests should use fava-signer-local to sign their shit, yes. And introducing a different signing pathway via `Keys` is not good; things should always sign in the intended way via fava.sign(....)

2026-10-25, current conversation; exact session and UTC time unavailable. *Adjacent* (fava-signer,
Verification): tests sign through the signer with `fava-signer-local`; there is no `Keys` type.

An agent noted that tests which sign through `fava.sign` are asynchronous; the user answered "ok, I
think that's fine".

> Nip 42 is not even supported yet. Delete its test, all the things that are reverifying id a signature produced is valid in the tests should go; once it's ready only the local signer crate should have a test to check if signatures produced are valid

2026-10-26, current conversation, relayed by the coordinating session; exact session and UTC time
unavailable. *Adjacent* (fava-signer-local, Verification): the NIP-42 relay fixtures and the
`nip01-wire` helper are deleted; tests do not re-verify signatures.

> this should be implemented in fava-nip19, not on fava-primitives; and it should support ALL fucking encodings... not just a couple.... ffs

2026-10-26, current Codex conversation; exact session and UTC time unavailable. NIP-19 codecs
move to [fava-nip19](nip19.md), replacing the earlier `npub`/`nsec` helpers here.

> it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like

2026-10-26, current Codex conversation; exact session and UTC message time unavailable. This
changes A2/A3's placement of `EventBuilder` here. The complete request and the new DSL/JSON
contract are in [fava-event-builder](event-builder.md).

> public key is ALWAYS hex
> secret key is ALWAYS hex (and should be called "private key", not "secret")
>
> nsec => bech32 private key
> npub => bech32 public key

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.

> let filter = Filter::new().kinds(1).authors(current_account_follows)

2026-11-02, Claude Code session; exact id and UTC time unavailable; the full question, which
changes the filter later, is quoted in [fava-observations](observations.md#a-filter-the-app-changes-later).
*Adjacent*: the app's `Filter` becomes a handle, and this crate's one-instant filter is renamed
(A20).

> a filter's kinds().... can't it just be a number or array of numbers? insstead of having to do kinds(Kind::from(<actual-number>)) -- is there any benefit from having that `Kind` type at all?
>
> no, I don't like it; is_*() functions should just be helpers or something; I dont want to fucking have to wrap simple numbers for no reason. and TEXT_NOTE and shit like that could just be constants like const KIND_TEXT_NOTE = 1....

2026-11-04, Claude Code session; exact id and UTC time unavailable. The second message rejects an
agent's proposal to keep `Kind` with number conversions. Removes `Kind` (A21).

> we need somethinger nicer than this imo

> the immediate thing would be to have wrappers on common patterns like "extract all 'e' tags, uniq() them".

> 1. I need more explanation about what you are proposing for the "tally" 2. an agent is removing `Kind` type; I want just .kinds(6) or kinds(KIND_TEXT_NOTE) 3. I think we should keep the dsl like fava.subscribe(...).flat_map(event_ids) or .flat_map(authors) 4. perhaps a way to do the "tally" thing would be to have other functions besides flat_map like .sorted_flat_map(tagged_events, "chronollogical") or .sorted_flat_map(hashtags, "count")

> these proposal lgtm

2026-11-04, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is
unavailable. The first, of a closure that maps reposts to the event ids in their `e` tags; the
second, his idea of the first step; the third, his answer to an agent's proposal of a tally and
extractor methods (point 4 is an idea, "perhaps"); the fourth, his answer to an agent's proposal
of named mapping functions passed to `flat_map`, plain numeric kinds, and a typed
`By` order. *Adjacent*: this crate owns the events' values and tag readers (A22). The whole
exchange is in [fava](fava.md#a-nicer-surface-for-composed-subscriptions).

> 4. I would prefer to not have to allow/reject any filter -- if there's no reason to have that validation of whether the filter received something known or not, then just dont validate it. If there's something beyond too-eager, validate-things-just-in-case, then I'm ok if for now we can't support unknwon filters. But we'd need to revisit that because supporting unknown filters would be good.

2026-12-05, current session (exact UTC time unavailable). Answering an agent's proposal to reject
unknown non-`#` filter keys when decoding wire filters for [fava-relay-server](relay-server.md):
`FilterSnapshot::Deserialize` ignores unknown non-`#` keys rather than rejecting them (matching
`Event::Deserialize`), with supporting unknown/custom filter fields noted to revisit later (A24).

## Assumptions

- A27. **Scoped filter tag masks (`FilterTagMask`, `PreparedEvent::new_for_mask`, 2026-12-30).**
  `FilterTagMask` is a 52-bit ASCII single-letter tag bitmask (re-exported at the crate root) and
  `FilterIndex::tag_mask()` tracks the exact active mask across indexed non-empty filters in O(1).
  `PreparedEvent::new_for_mask(event, mask)` indexes only tag letters in `mask` (visiting 0 tags
  when `mask.is_empty()`), and `PreparedEvent::start_for_mask` / `advance_tag_slice` bound raw tag
  extraction to at most `PreparedEvent::MAX_TAG_VISITS_PER_SLICE` (64) tag visits per slice.
- A26. **Single-owner inverted `FilterIndex<K>` (2026-12-03, agent placement).**
  `fava-primitives::filter_index` (re-exported at the root as `FilterIndex<K>`) is the single
  inverted filter index shared by `fava-observations` and `fava-relay-server`. Each filter anchors
  in selectivity order: `filter.matches_nothing()` maps to `Anchor::Empty` (not indexed, so an
  empty-set filter never enters the broad bucket), then `Ids`, `Authors`, smallest single-letter
  `Tag`, `Kinds`, and `Broad`. It matches against one `PreparedEvent` per incoming event and
  exposes deduplicated key lookup (`matching`, used by `fava-relay-server`) and slot-preserving
  lookup with a key skip predicate (`matching_slots`, used by `fava-observations`).
- A25. **Bidirectional NIP-01 wire framing (`fava_primitives::wire`, 2026-12-03).**
  `ClientMessage`, `RelayMessage`, `WireError`, `encode_client_message`, `decode_client_message`,
  `encode_relay_message`, and `decode_relay_message` live once in `fava-primitives::wire` (and are
  re-exported at the crate root) so `fava-relay` and `fava-relay-server` share one NIP-01 codec
  without either depending on the other. `RelayMessage::Ok.message` is `String` (clean break from
  `Option<String>`). `fava-relay::wire` re-exports `ClientMessage`, `RelayMessage`, and
  `WireError` and delegates `encode`/`decode` here ([fava-relay](relays.md) A69).
- A24. **`FilterSnapshot` wire deserialization (2026-12-05, user ruling above; updates A12).**
  `FilterSnapshot` implements custom `Deserialize` for NIP-01 wire filters (`ids`, `authors`,
  `kinds`, `since`, `until`, `limit`, and `#<ASCII letter>` string arrays): rejects duplicate JSON
  keys, malformed `#` keys, `null` optional values, and negative integers; preserves empty arrays
  (`Some(BTreeSet::new())`, where `matches_nothing() == true`) and `limit: 0` (`Some(0)`); and
  ignores unknown non-`#` keys (such as `"search"` or custom extension fields), matching
  `Event::Deserialize`. **Open to revisit**: preserving and supporting unknown/custom filter
  fields on `FilterSnapshot` is deferred for a later revisit per the user's 2026-12-05 note.
- A23. **`Decrypted` (2026-11-06, agent placement).** `Decrypted { pub event: Event, pub
  plaintext: String }` is an event and the plaintext of its encrypted content, the event left as it
  is. `fava.decrypt` returns it and `fava-nip51`'s `List::from(&Decrypted)` reads it
  ([fava](fava.md) A50, [fava-nip51](nip51.md) A2); it lives here because both name it and
  `fava-nip51` depends on no signer. It is a plain value: nothing here decrypts.
- A22. **Mapping functions (2026-11-04, the user's words above).** The crate exports, at the root,
  plain functions from `&Event` to the values the event names, in the shape `fava`'s `flat_map`
  takes: `ids` (the event's own id) and `authors` (its author), each an array of one; `event_ids`
  (the ids of its `e` tags whose value is hex), `public_keys` (the keys of its `p` tags whose value
  is hex, whatever the event's kind: `fava_follows::followed_keys` is the read of a contact list),
  `coordinates` (its `a` tags), `hashtags` (the values of its `t` tags) and `identifier` (the value
  of its first `d` tag), each an owned `Vec` or `Option`, because a function that returns an
  iterator borrowing the event does not fit `flat_map`'s bound. `Tags::public_keys`,
  `Tags::hashtags`, `Tags::event_ids`, `Tags::coordinates` and `Tags::identifier` are gone: their
  bodies are the functions, the one door to those readings. `fava-event-model` reads deletion
  targets through `event_ids` and `coordinates`, and `Event::coordinate` through `identifier`.

- A1. **Owner.** `fava-primitives` is the bottom of the dependency graph. It does no I/O, holds no
  policy and no private key, and contains no signing code. It depends on no fava crate.
- A2. **Types.** `Event`, `EventId`, `PublicKey`, `Signature`, `Tag`, `Tags`, `SingleLetterTag`,
  `Timestamp`, `Coordinate`, `FilterSnapshot` with its matching and `RelayUrl` (wraps
  `url::Url`). A kind is a plain `u16`, not a type (A21).
  `Event` is `{ id, pubkey, created_at, kind, tags, content, sig: Option<Signature> }`; `sig` is
  `None` until a signer answers.
- A3. **Building.** [fava-event-builder](event-builder.md) owns `EventBuilder`, its DSL, JSON
  drafts and finalization. `fava-primitives` owns the event type and the canonical id operation
  called by finalization. The result is an `Event` with `sig == None`; there is no
  `UnsignedEvent` or second event type. Signing is a separate operation.
- A4. **Id and verification.** The id is SHA-256 over the NIP-01 serialization
  `[0, pubkey, created_at, kind, tags, content]` written with `serde_json`. `Event::verify` checks
  the id and the BIP-340 signature with `secp256k1`. Verification happens once, at the input edge
  ([Boundaries](boundaries.md)); `fava-primitives` only provides it.
- A5. **Signing.** `fava-signer-local` owns the private key, key generation and BIP-340 signing.
  `Signer::signature` takes `&Event` and returns a future of the `Signature`
  ([fava-signer](signer.md) A2); `Signer::sign(draft)` finalizes an `EventBuilder`, `Event` or
  `&Event` as the signer and returns the signed `Event` (A10). `Scoped::sign(draft)` does the same
  with its scope's signer.
- A6. **Dependencies.** `secp256k1`, `sha2`, `serde_json`, `serde` and `url`. Hex encoding is
  hand-written. NIP-19 encoding belongs to [fava-nip19](nip19.md).
- A7. **Difference from `nostr`: coordinates.** An `a` tag splits into at most three parts
  (`kind:pubkey:d`), so a `d` tag may contain colons.
- A8. **Difference from `nostr`: kind 41.** Kind 41 is not replaceable.
- A9. **Difference from `nostr`: hex only.** `p` tags, `public_keys`, `PublicKey`'s
  `FromStr` and the NIP-11 `self` field take hex public keys only. An app that accepts `npub` as
  input converts it through `fava-nip19` before it reaches core operations.
  `PublicKey` stores 32 bytes; its text, including `Display` and JSON serialization, is hex.
- A10. **Relay URLs.** `RelayUrl` accepts `ws` and `wss` only. `wss://a` equals `wss://a/` and
  keeps the spelling it was parsed from.
- A11. **Tags.** `Tag::hashtag` lowercases its value. An empty tag array does not parse. NIP-65
  `r` tag parsing belongs to `fava-router-outbox`, not to `fava-primitives`: a tag with an unknown
  or empty marker is rejected, not read as unmarked, and an unparsable URL skips the tag.
  `identifier` reads the first `d` tag and is `None` when that tag has no value.
- A12. **Filters (updated by A24).** `FilterSnapshot` has no `search` field; A24 adds custom
  `Deserialize` (ignoring unknown non-`#` keys) for shared wire decoding. Matching is the existing
  rule, moved from `fava-event-model`; A19 sets its empty-set case, and A20 renames it
  `FilterSnapshot`.
- A19. **An empty set matches nothing (proposed 2026-11-02, awaiting the user).** A `FilterSnapshot`
  whose `ids`, `authors` or `kinds` is present and empty matches no event, as an empty tag set
  already does and as NIP-01 reads (the event's pubkey "must be one of these"). Today
  `matches_fields` treats an empty set as no constraint (`authors.is_empty() || ..`) and
  `fava-event-store-sqlite` drops the condition, so `FilterSnapshot::new().kind(KIND_TEXT_NOTE).authors([])`,
  which an app's `map` builds for a signed-out account or an empty follow list, reads every
  author's notes, and fava-subscriptions sends `"authors":[]` to relays, which read it variously.
  That breaks the user's 2026-09-06 agreement that no selected account means no matching authors,
  never an unrestricted query (ledger, fava-signer). `matches_nothing()` reports such a
  filter for fava-subscriptions (A48 there). The SQLite backend turns an empty set into a false
  condition, and the store conformance case built from empty sets expects no events.
  Proposed with [Protocols](protocols.md) A28 and [fava](fava.md) A32 (the app's `Filter`), which
  rely on it.
- A20. **The one-instant filter is `FilterSnapshot` (proposed 2026-11-02; the name is open, for the
  user).**
  `fava-primitives`' `Filter` is renamed `FilterSnapshot`; its fields, setters, `Serialize`,
  matching and A19 are unchanged. The name `Filter` goes to the app's handle, built in
  `fava-observations` and owned by `fava` since 2026-11-03 ([fava](fava.md) A32), which the user wrote as
  `Filter::new().kinds(1).authors(..)` and changes later. A snapshot is what a `Filter` reads at one
  instant, which is how every reader uses it: `fava-relay` serializes it into a REQ and compares
  equal REQs, matching here and the stores' queries read it, routing narrows it,
  `fava-subscriptions` and `fava-observations` hold `Live<Vec<FilterSnapshot>>`, and
  `RelayRequest::filters` and `Observation::filters()` report it. "Snapshot" is already what a
  `Live` read is called (`Live::snapshot`). It stays here, with no `fava-live` dependency.
  Rejected names: `ReqFilter`, because matching and store queries are not REQs; `NostrFilter`,
  because both types are Nostr filters; `FilterValue`, because in `fava-live` a `Value` is the
  writable side, the opposite of a snapshot; `RawFilter` and `FilterSpec`, which say nothing of how
  it differs from `Filter`. Its by-value builder stays for owner crates' fixed reads and tests (a
  `fava-feed` page bound, a store query); no app call takes a `FilterSnapshot`. Built 2026-11-02
  (commit 638639e1): `Filter` in the specs is the app's handle (fava A32), and the
  one-instant type is always written `FilterSnapshot`.
- A21. **A kind is a `u16` (2026-11-04).** There is no `Kind` type, alias or conversion. This
  follows the user's 2026-11-04 ruling quoted under Requested. `Event::kind`, `Coordinate::kind`,
  `FilterSnapshot::kinds`, `compute_id` and every other crate's kind field or argument are `u16`.
  `fava-primitives` exports, at the crate root, the constants `KIND_METADATA` (0),
  `KIND_TEXT_NOTE` (1), `KIND_CONTACT_LIST` (3), `KIND_EVENT_DELETION` (5), `KIND_COMMENT` (1111)
  and `KIND_RELAY_LIST` (10002), and the `const fn` helpers `is_replaceable(u16)` (0, 3, 10000 to
  19999; kind 41 stays ordinary, A8), `is_ephemeral(u16)` (20000 to 29999) and
  `is_addressable(u16)` (30000 to 39999). Serialization, ordering and event ids are those of the
  former wrapper's `u16`. `Coordinate::from_str` reports a kind that is not a number from 0 to
  65535 as a `ParseError`.
- A13. **Correctness oracle.** A small committed corpus of real events served by relays
  (`crates/fava-primitives/tests/corpus.jsonl`), each carrying its own `id`, whose ids the tests
  recompute and whose JSON they round-trip; unit tests for the tag and URL cases above and for
  each difference from `nostr` (A7 to A11). The id rule matches `nostr` 0.45.3 byte for byte, and
  the corpus is what shows it. There is no differential harness against `nostr`.
- A17. **Signature coverage.** Tests do not re-verify signatures that fava produced, and
  `fava-primitives` has no signature-verification test and no BIP-340 vectors. The one
  signature-validity test is in `fava-signer-local`: it signs an event and checks it with
  `Event::verify`, and checks that another key's signature fails. `Event::verify` is called at
  ingest in `fava-relay`; its id and missing-signature branches are covered in `fava-primitives`.
- A18. **Relay URL edge.** A relay URL containing `://` more than once is rejected, as `nostr` does.
  Parse errors are one `ParseError` carrying a fixed message.
- A14. **Tests sign through the signer.** `fava-test-support` has `TestAccount::new(name)`: a
  `fava-signer-local` signer, `.signer()` and `.note(content, timestamp).await`. Tests
  that sign are `#[tokio::test] async`.
- A15. **Deletions that come with this.** `event_references` in `fava-routing` (every caller
  passes `[]` and nothing reads it) and `experiments/communication-broadcast`.
- A16. **Order of work (done).** Step 1 created `fava-primitives` and moved `Event` and the filter
  matching into it, still on `nostr` field types. Step 2 made one event type everywhere and
  changed signing as in A3 and A5. Step 3 swapped the field types and imports workspace-wide, and
  step 4 removed the `nostr` dependency. The differences from `nostr` (A7 to A11) took effect at
  step 3. No workspace crate depends on `nostr`.

## Design

`fava-primitives` is the single definition of Nostr's values, bidirectional NIP-01 wire framing
(`wire`, A25), and inverted filter indexing (`FilterIndex`, A26). Every other crate imports them
from here, so an event read from a relay, held in a store, built by an app, served by
`fava-relay-server`, and signed by a signer is one type, and no crate converts between
representations (A1, A2, A24–A26). `FilterSnapshot` serializes and deserializes NIP-01 filters,
preserving empty sets and `limit: 0` while ignoring unknown non-`#` keys (A24).

An app builds an event, finalizes it for an author and asks `Fava` to sign it:

```rust
use fava_event_builder::EventBuilder;

let event = EventBuilder::new()
    .kind(1)
    .set_content("hello")
    .add_tags([])
    .created_at(Timestamp::from_secs(1_700_000_000))
    .finalize(author)?;              // sig == None
let signed = fava.scoped(Scope::new().with_signer(signer))
    .sign(event).await?; // the scope's signer signs
fava.publish(Arc::new(signed))?;
```

Signing is the only way a signature is made. The private key lives in one `fava-signer-local`
signer, which the app holds and tells the scope (A5). Tests take the same path (A14).
