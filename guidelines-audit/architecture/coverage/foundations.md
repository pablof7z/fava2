# Foundations, live state, and signers

Reviewed at `c64ee034`. These nine crates define common values and matching, event construction,
live reads and wake signals, text encodings, signing, and decrypted-payload storage. The audit
traced the implementation and its use across those boundaries. It checked both the ordinary Rust
paths and the authored Swift projections. [Inventory](../inventory.md#rust-source-checklist) ·
[Owner map](../../../docs/specs/boundaries.md#L1418-L1433)

## New findings

[Foundations findings index](../findings/foundations/README.md)

- [A relay URL can change its address when rendered](../findings/foundations/relay-url-text-changes-its-address.md). Reproduced with the public parser.
- [Collecting live views computes an input before anyone reads it](../findings/foundations/collecting-live-views-computes-an-unread-input.md). Reproduced with `Value`, `map`, `all`, and clone.
- [Reading a derived value checks the same sources again for closure](../findings/foundations/derived-snapshots-repeat-the-dependency-walk.md). Source evidence.
- [A fixed wake cursor rebuilds its inputs after each wake](../findings/foundations/fixed-wake-cursors-rebuild-their-inputs.md). Source evidence.
- [An owned event is copied when it becomes a draft](../findings/foundations/event-draft-copies-the-event-it-consumes.md). Source evidence.
- [Event construction repeats one tag insertion rule](../findings/foundations/builder-repeats-tag-insertion-policy.md). Source evidence.
- [A one-off filter can index tags on an event it already rules out](../findings/foundations/nonmatching-events-still-build-tag-indexes.md). Source evidence.

The earlier review's concurrent filesystem write, simultaneous cache miss, duplicated public-key
tag decoding, JSON draft default, and derived read or cursor wording findings still match the
source examined here. They are linked below where the relevant operation was reviewed.

## Source and operation coverage

The syntax inventory yields **323 authored production functions or methods across 27 Rust
implementation files** and **252 test or test-support operations across nine separate test files
and the two implementation files with inline tests**. The production count includes trait
declarations, explicit implementations, and 31 authored Swift projection operations. The
generated `hex_value!`, `hex_object!`, and setter macro patterns are described separately in
their source rows. No generated exports or derived trait methods are added to the count. The
counts include nested named Rust functions. Closures were reviewed in their enclosing operation.
None of the nine crates has a tracked Swift implementation file of its own.
[Public-interface counting limits](../inventory.md#public-interface-evidence)

### fava-primitives · 124 operations

| Source | Operations and decisions | Ownership judgment |
| --- | --- | --- |
| [Event values](../../../crates/fava-primitives/src/lib.rs#L1-L150), 5 | Coordinate, ID calculation, verification, error display, and crate exports. An event holds its fields and optional signature; calculating and verifying read those fields. | Keep the canonical ID and verification here. The builder supplies values, fava-events chooses when to verify an arrival, and the local signer produces the signature. Computing an event's ID through the method delegates to the same implementation the builder uses. |
| [Coordinates](../../../crates/fava-primitives/src/coordinate.rs#L1-L65), 4 · [Parse error](../../../crates/fava-primitives/src/error.rs#L1-L21), 2 · [Time](../../../crates/fava-primitives/src/time.rs#L1-L62), 7 | Coordinate construction, identifier setter, text parse and format; fixed messages; seconds, epoch, clock, conversions and text. | Shared value operations. Keep colon splitting in one formatter/parser pair and the default clock choice in finalization. Callers needing deterministic time provide the timestamp. |
| [Hex operations](../../../crates/fava-primitives/src/hex.rs#L1-L112), 3 · [Key, ID and signature](../../../crates/fava-primitives/src/ids.rs#L1-L28), 1 · [Kind classes](../../../crates/fava-primitives/src/kind.rs#L1-L28), 3 | Byte encode, decode and digit; the macro generates the same byte/text/serde operations for three distinct types; key point conversion; replaceable, addressable and ephemeral tests. | Distinct types preserve meaning while hex construction and validation are shared. A key holding bytes and a key used as a curve point are different contracts. A shared addressable classification belongs here. |
| [Tag name](../../../crates/fava-primitives/src/tag.rs#L1-L93), 9 · [Tag row](../../../crates/fava-primitives/src/tag.rs#L95-L219), 18 · [Tag list](../../../crates/fava-primitives/src/tag.rs#L221-L276), 8 | Letter conversion, ordered comparison, display and parse; row parsing, constructors, first value, consuming and borrowed access, serde; list construction, expiration and collection access. The letter macro supplies named constants. | Keep one structure rule for non-empty tag rows and first values. A semantic owner decides whether it needs a tag and may require additional values. Raw tags may preserve duplicates. The constructor lowercases hashtag text. A filter compares the actual supplied value and may intentionally address noncanonical incoming tags. |
| [Tag and event extraction](../../../crates/fava-primitives/src/mapping.rs#L1-L63), 7 | Own IDs, authors, referenced IDs and keys, coordinates, hashtags, first identifier. | These are generic projections. Follow policy and first-peer choice live with their owners. Reading raw public-key lists again in other crates is a separate duplicate. [Earlier duplicate finding](../../connections-and-delivery/public-key-tag-parsing.md) |
| [Filter representation and wire fields](../../../crates/fava-primitives/src/filter.rs#L1-L229), 25 · [Matcher](../../../crates/fava-primitives/src/filter.rs#L231-L291), 5 | Constructors and union setters, tag aliases, everything/nothing predicates, serialization; exact field matching, prepared single-letter index, index values and matching against it. | Keep one exact predicate for Rust consumers. SQL physical filtering and relay request sharing have distinct jobs. Live filter fields retain app expressions, while this snapshot is the resolved query. Eager full tag preparation in the one-off path still wastes work when header fields disqualify the event. |
| [Relay address](../../../crates/fava-primitives/src/relay_url.rs#L1-L115), 11 | Parse and URL text, equality and hashing, ordering, display, Rust parsing and serde. | Pool and scope should not normalize addresses independently. The address text currently fails to round-trip parsed identity for a normalized path. The extra scheme-separator rejection is a separate, documented agent choice, demonstrated in existing tests. It is not required by the type's root-slash equivalence. [Assumption](../../../docs/specs/primitives.md#L199-L200) · [Test case](../../../crates/fava-primitives/src/tests.rs#L450-L469) |
| [Swift projection](../../../crates/fava-primitives/src/uniffi.rs#L1-L137), 16 | Relay parse and text, three kind predicates, error description, event fields, coordinate, compute ID and verify. Also two hex-object methods per key, ID and signature from the macro, and a generated timestamp bridge. | Uses native parse and rule ownership. String and tag copying cross the foreign interface. This audit did not time field-by-field reads or generate Swift source to count the exports. |

### fava-event-builder · 50 operations

| Source | Operations and decisions | Ownership judgment |
| --- | --- | --- |
| [Content and mention inputs](../../../crates/fava-event-builder/src/lib.rs#L1-L237), 10 | Text and pending content conversion, two recipient forms, trait and shared-handle forwarding, mention selection and formatting, completion, supported mention types. Review includes the exported content macro. | User chose the literal template form. The builder owns mention text and required tags; the codec owns bytes and text encoding. The mention form intentionally uses a structured public-key reference without hints and treats ordinary replaceable events differently from the bare sharing helper. Unifying those choices as one default operation would alter the documented forms. [Mention choice and behavior](../../../docs/specs/event-builder.md#L339-L379) · [Share reference choices](../../../docs/specs/nip19.md#L66-L83) |
| [Draft state and conversions](../../../crates/fava-event-builder/src/lib.rs#L239-L366), 7 | JSON import, borrowed/owned event conversion, three publication input conversions, empty constructor. A draft owns editable fields, pending content, and a refusal. | JSON preserves supplied identity fields while deriving a fresh event clears them by the user's decision. Owned conversion needlessly copies buffers. `Publishable` distinguishes a draft from an existing event. Its current home permits the blanket Rust conversion, but publication preparation and delivery remain with `fava-publications`. [Reason for enum placement](../../../docs/specs/event-builder.md#L456-L464) |
| [Reply and finalization](../../../crates/fava-event-builder/src/lib.rs#L368-L527), 6 · [Protocol row helpers and errors](../../../crates/fava-event-builder/src/lib.rs#L713-L826), 5 | NIP-10 vs NIP-22, insertion and its predicate, finalization; marked row, allowed scope rows, root selection and marker helper, error description. | Reply policy belongs with the owned draft operation. The two protocols differ in which tags they require. Preserving preset event fields is a human decision. The builder delegates ID hashing and does not sign or send. |
| [Draft trait](../../../crates/fava-event-builder/src/lib.rs#L529-L711), 19 | Mutable and shared access for implementers, tags and content readers, refusal, text and pending state changes, raw tag insertion and removal, semantic tag setters, creation time and identity setters, encryption handoff; direct builder accessors. | A shared trait gives profile/list wrappers the same setters. Raw and semantic operations intentionally differ. The repeated conditional insertion in semantic paths should use one procedure. The cipher backend is injected; the draft owns pending-to-ciphertext transition and the resulting author. [Draft rule](../../../docs/specs/event-builder.md#L437-L447) · [Pending encryption](../../../docs/specs/event-builder.md#L465-L478) |
| [Swift projection](../../../crates/fava-event-builder/src/uniffi.rs#L1-L56), 3 | Empty, reply and event-tag entry points, plus four setter macro invocations forwarding kind, text, key tag and time. | Shares Rust policy and copies the underlying draft when returning a changed Swift handle. Swift does not repeat reply or tag construction. Copy cost in a long Swift edit chain is unmeasured. |

### fava-live · 71 operations

| Source | Operations and decisions | Ownership judgment |
| --- | --- | --- |
| [Shared state, registration and notification](../../../crates/fava-live/src/lib.rs#L1-L249), 9 · [Producer operations](../../../crates/fava-live/src/lib.rs#L252-L525), 11 | Error and identity, close and retained-registration operations, notification; producer attach, clone, capture, snapshot, revision, close, immediate or delayed replacement. | One producer writes each value. Closing remains separate from delivering its last pending wake. Immediate notification keeps a sender long enough to close after retired destructors; delayed notification must not keep the producer open. Keep user destructors and wake signaling out of the observation locks. |
| [Capture](../../../crates/fava-live/src/lib.rs#L528-L599), 5 · [Cursor](../../../crates/fava-live/src/lib.rs#L600-L810), 8 · [View operations and attachment](../../../crates/fava-live/src/lib.rs#L812-L1125), 10 | Captured value, revision and closure; watch setup, fresh/copy cursor, dynamic refresh, visit, change wait, closure and first ready wait; view clone, identity, reads, waits, keep-alive and dependency description. | Source, view, and cursor retain different objects. A cursor holds wake state instead of work registrations. Fixed cursors use the dynamic rebuild even with no moving sources. Cloning a view and cloning a cursor have intentionally different histories; one older write-up still mixes them. [Earlier wording finding](../../primitives-and-protocols/live-signal-clones-disagree-in-the-spec.md) |
| [Derived source graph](../../../crates/fava-live/src/derived.rs#L1-L146), 16 · [Memo and derived handle](../../../crates/fava-live/src/derived.rs#L148-L239), 6 · [Combinators](../../../crates/fava-live/src/derived.rs#L241-L409), 6 | Traits, erased input, merge, collection, leaves, revisions, closure and dependencies; before/after validation, memo installation and capture; fixed, general derived, map, zip, conversion and dynamic all. | Deduplicating shared leaves addresses an observed composed-query workload. Preserve the distinction between ownership and change descriptions. A read repeats graph work and collects closure under the memo lock. Construction and cloning of a dynamic handle can also evaluate unread inputs. Two independent producers still cannot make their separate writes atomic. [Observed CPU complaint and design](../../../docs/specs/live-values.md#L398-L425) · [Earlier independent-input finding](../../primitives-and-protocols/live-values-cannot-group-independent-writes.md) |

### fava-nip19 and fava-nip49 · 20 operations

| Source | Operations and decisions | Ownership judgment |
| --- | --- | --- |
| [NIP-19 encoding and reference choices](../../../crates/fava-nip19/src/lib.rs#L1-L191) · [NIP-19 decoding and fields](../../../crates/fava-nip19/src/lib.rs#L193-L294), 10 | Error, format-specific checksum, enum encoding, event and key share choices, parser dispatch, field and relay packing, length decode, UTF-8, structured field parsing. | Keep the shareable-text decision here. Both API projections rely on the same low-level encoding. Relay hints are text as provided. Importing a curve private key is a signer job. Deprecated `nrelay` is a deliberate wire format choice. |
| [NIP-19 Swift](../../../crates/fava-nip19/src/uniffi.rs#L1-L45), 5 | Error description, general encode/decode and event/key share helpers. | Direct delegation; no Swift share rule. Private-key byte bridging is common. |
| [NIP-49](../../../crates/fava-nip49/src/lib.rs#L1-L150), 5 | Error, encrypt/decrypt, deterministic construction step used by public encryption and tests, and password derivation. | `ncryptsec` owns its own password and payload contract, independent of signer or storage. The shared Bech32 dependency is lower-level than either codec. Similar Bech32 calls do not make these the same policy. Its caller controls where to run the password work. [Terminal login bridge](../../../examples/fava-repl/src/convert.rs#L516-L535) · [Key export design](../../../docs/specs/nip49.md#L69-L78) |

### fava-signer and fava-signer-local · 51 operations

| Source | Operations and decisions | Ownership judgment |
| --- | --- | --- |
| [Signing and decrypt selection](../../../crates/fava-signer/src/lib.rs#L1-L142), 8 · [Forwarding and capability](../../../crates/fava-signer/src/lib.rs#L144-L181), 6 · [Errors](../../../crates/fava-signer/src/lib.rs#L183-L277), 5 | Key, signature and encryption access, draft signing convenience, ciphertext dispatch, draft encrypt adapter, peer rule; shared-handle forwarding, cipher-part interface, errors. | Keep one async signature request; direct signing and publication prepare inputs for different jobs. Key choice, cipher-form detection, and peer policy are distinct. Generic tag parsing already exists and need not be copied to implement first-peer choice. The encryption store and default session are outside this crate. |
| [Signer Swift marker](../../../crates/fava-signer/src/uniffi.rs#L1-L24), 1 | Marker for Rust signers a Swift app can hold, and sign-error showing. | Marker carries the same signer into session selection. Swift defines no signing loop or crypto. |
| [Local key and conversion](../../../crates/fava-signer-local/src/lib.rs#L1-L102), 7 · [Local signing and cipher parts](../../../crates/fava-signer-local/src/lib.rs#L104-L191), 10 | Key creation, raw key bytes, validated imports and debug; signer key and signature, source-key sharing, peer point derivation, randomness and both cipher adapters. | One owned keypair backs both adapters. Distinct encryption formats share the necessary peer derivation. The signer must refuse an event authored by another key if used directly, while publication can reject such work before installing it. These are different decision times. The older statement that no other owner compares keys is too broad. [Signer rule](../../../docs/specs/signer.md#L650-L656) · [Publication admission](../../../crates/fava-publications/src/lib.rs#L639-L667) |
| [Local NIP-04](../../../crates/fava-signer-local/src/nip04.rs#L1-L34), 2 · [Local NIP-44](../../../crates/fava-signer-local/src/nip44.rs#L1-L124), 6 · [Local Swift](../../../crates/fava-signer-local/src/uniffi.rs#L1-L63), 6 | Encrypt/decrypt by format; derived keys, length and authentication, ciphertext codec; local creation, raw import/export, public key and trait handle. | Algorithm details belong with the concrete key implementation. Both decryptions must parse their own format after the common dispatcher chooses a part. Similar wrapper calls are necessary boundaries. Swift delegates import validity and key creation. Actual apps own their signers and key-file choice. [Groups app sign-in](../../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L98-L124) |

### fava-encryption-store and fava-encryption-store-fs · seven operations

| Source | Operations and decisions | Ownership judgment |
| --- | --- | --- |
| [Store contract](../../../crates/fava-encryption-store/src/lib.rs#L1-L33), 2 · [Filesystem store](../../../crates/encryption-store/fs/src/lib.rs#L1-L63), 5 | Read and record a plaintext by reader, peer and ciphertext; filesystem constructor, path, reading, recording and temporary-file rename. | Keep storage key scope and drop-on-error contract in the trait. File naming and publication of a complete file are filesystem choices. The shared temporary path leaves the latter promise broken. The signer owns decryption, and the assembly owns session resolution and cache-first ordering. [Human placement and access decision](../../../docs/specs/fava.md#L616-L637) · [Earlier temporary-file finding](../../primitives-and-protocols/cache-writers-share-a-temporary-file.md) · [Earlier simultaneous-miss finding](../../primitives-and-protocols/a-cache-miss-can-decrypt-the-same-content-twice.md) |

## Calls across the boundaries

| Production caller | What it uses and what remains its job |
| --- | --- |
| `fava-events` | Decides when an arrived event is verified, then uses the shared ID and signature checks. It owns admission and effects. A separate forwarding or storage component need not repeat it. [Admission flow](../../../crates/fava-events/src/lib.rs#L222-L240) |
| `fava-observations`, `fava-event-store`, both physical stores | Observations use the prepared exact match to confirm candidates. Physical SQL translates matching for indexed reads, while memory uses the same Rust predicate. The shared cache owns final visibility, and some one-off matcher calls repeatedly build the same tag index for alternatives. [Observation matcher use](../../../crates/fava-observations/src/lib.rs#L165-L184) · [Logical query](../../../crates/fava-event-store/src/lib.rs#L365-L467) · [SQL adapter](../../../crates/event-store/sqlite/src/records.rs#L54-L224) · [Memory adapter](../../../crates/event-store/memory/src/lib.rs#L127-L155) |
| `fava`, `fava-nip51`, `fava-publications` | The facade owns current-session and store sequencing. The list supplies its draft without picking a cipher. Direct signing delegates a draft to the signer, whereas a publication retains an event and calls the primitive signature later. [Facade](../../../crates/fava/src/lib.rs#L355-L454) · [Draft trait boundary](../../../crates/fava-event-builder/src/lib.rs#L529-L543) · [Publication signing](../../../crates/fava-publications/src/lib.rs#L1098-L1123) |
| `fava-relay-pools`, `fava-subscriptions`, and `fava` composition | These parts own their values and read or await signals with `fava-live`. The live crate has no Nostr or app imports. A cursor can safely stay alive after dropping the value owner. Caller-owned watchers still decide when to stop. [Pool count](../../../crates/fava-relay-pools/src/lib.rs#L68-L96) · [Read wake attachment](../../../crates/fava-subscriptions/src/lib.rs#L553-L592) · [Composition](../../../crates/fava/src/meet.rs#L150-L200) |
| `fava-repl` and Swift examples | The terminal delegates draft tag operations and key/reference encoding to the corresponding Rust crate. Swift apps obtain native signer handles, and the Rust projection calls the same conversions. [Terminal draft calls](../../../examples/fava-repl/modules/fava_event_builder/mod.rs#L144-L167) · [Terminal sharing](../../../examples/fava-repl/modules/fava_nip19/mod.rs#L22-L54) · [iPhone session](../../../examples/fava-showcase/ios/Sources/ShowcaseApp.swift#L31-L58) |

## Verification and remaining limits

- At `c64ee034`, a fresh default Bazel run of the nine package patterns covered **16 test
  targets, all passing**. This includes the builder's scenario target, the native Rust unit
  tests, and the applicable documentation tests. The five Swift-enabled library targets
  for `fava-primitives`, `fava-event-builder`, `fava-nip19`, `fava-signer`, and
  `fava-signer-local` also built with `--//:uniffi`. That build checks Rust projections.
  It does not establish generated Swift API coverage or a device result.
- A temporary Bazel binary linked the normal public libraries and reproduced the two marked cases.
  The URL check opened no connection. The live check counted execution of a real mapped input,
  without reading the collected output. The complete checks are in their finding pages.
- Exact-clone leads included forwarded encryption calls, formatted error descriptions, tests
  in `fava-live`, and projections between terminal and Swift-facing code. A shared signature or
  error description had no independently duplicated policy in those call paths. The new
  insertion finding came from comparing the actual decisions rather than matching text.
- No benchmark isolated fixed-cursor overhead, derived lock hold duration, large draft
  copying, or per-filter allocation. The report identifies concrete repeated work without
  claiming the highest cost on an actual workload. Existing documented concurrency limits
  and the absence of new network/device runs remain separate.
