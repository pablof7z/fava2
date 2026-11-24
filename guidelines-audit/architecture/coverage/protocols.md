# Profile, follows, lists, and group ownership review

Reviewed at `c64ee034`. These crates turn ordinary events and queries into protocol values.
`fava-nip51` owns generic list rows and edits. `fava-profile`, `fava-follows`, and
`fava-simple-groups` own their protocol fields, kinds, and read requests. The shared builder,
query, signing, and publishing owners still perform those ordinary operations.
[Protocol ownership](../../../docs/specs/protocols.md#L1209-L1231) ·
[One path for shared operations](../../../docs/specs/boundaries.md#L332-L385)

## Findings

- [An unchanged private list needs encryption again](../findings/protocols/unchanged-private-list-is-reencrypted.md) was reproduced with the public list and draft operations.
- [One private group edit serializes every intermediate list](../findings/protocols/private-group-edit-serializes-every-intermediate-list.md) repeats work inside the generic list owner.
- [Saving a profile rebuilds its JSON for each field that needs a tag](../findings/protocols/profile-save-rebuilds-the-json-for-each-field.md) repeats full parsing, writing and tag searches in one conversion.
- [Two group member reads repeat the public-key row rule](../findings/protocols/group-member-reads-repeat-public-key-parsing.md) can use one existing rule and keep distinct attribution.
- [Several people can cause separate metadata reads for the same group](../findings/protocols/same-group-opens-metadata-once-per-person.md) identifies repeated logical work even when the relay can share requests.

I rechecked earlier findings against the same operations. The raw list content setter still
leaves known private rows unchanged, as a documented design choice. The matching function's
first branch can still treat a bare incoming tag name as a prefix of other rows. A caller can
still replace a group content filter in the configuration closure. The profile read still
applies its own rank after normal observation selection, and conversion still copies tag-only
values back into JSON only for its named keys. A direct wrong winner was not demonstrated for
the profile, which normally receives an already selected version.
[Independent list draft state](../../primitives-and-protocols/list-content-and-private-rows-can-disagree.md) ·
[Bare tag matching](../../primitives-and-protocols/a-tag-name-can-remove-a-whole-list-section.md) ·
[Group restriction](../../primitives-and-protocols/group-read-can-lose-its-group.md) ·
[Profile ranking](../../primitives-and-protocols/profile-chooses-its-own-newest-event.md) ·
[Profile field round trip](../../primitives-and-protocols/profile-fields-do-not-all-make-the-round-trip.md)

## Source and operation coverage

The source checklist and parsed Rust operation inventory agree on **152 authored production
functions and methods across 11 Rust modules**. There are **133** in the default build and
**19** in feature-only Swift bridge modules. The four handwritten Swift files add two method
bodies and two empty conformances. Counts include trait declarations, implementations, and
constructors. They exclude macro expansions and compiler-generated methods. The test groups
add **122** authored functions and methods in eight separate files and two inline modules.
[Repository source and syntax counts](../inventory.md#rust-source-checklist) ·
[Swift source list](../inventory.md#swift-terminal-and-build-surfaces)

| Package | Default Rust | Optional Rust | Handwritten Swift | Rust tests and helpers |
| --- | ---: | ---: | --- | ---: |
| [fava-nip51](../../../crates/fava-nip51/Cargo.toml) | One module, 17 | None | None | 21 |
| [fava-profile](../../../crates/fava-profile/Cargo.toml) | One module, 18 | One module, 10 | Two files, one body | 31 |
| [fava-follows](../../../crates/fava-follows/Cargo.toml) | One module, 13 | One module, 1 | One file, one body | 24 |
| [fava-simple-groups](../../../crates/fava-simple-groups/Cargo.toml) | Five modules, 85 | One module, 8 | One file, empty conformance | 46 |

### fava-nip51

| Source range | Operations and state examined | Judgment |
| --- | --- | --- |
| [List state, defaults, draft access, conversions](../../../crates/fava-nip51/src/lib.rs#L29-L98), 7 | `default`, `draft`, `draft_ref`, conversion to a builder, and constructors from borrowed or owned event or decrypted input. Private rows are either unknown or a retained JSON array. The builder keeps the original content plus any staged edit. | One reusable typed draft with distinct public and private inputs. No crypto or network role. The raw content setter can separate draft data from retained rows. |
| [New list, private read, public edits](../../../crates/fava-nip51/src/lib.rs#L101-L130), 4 | `new`, `private_items`, `add_item`, `remove_item`. Conversion filters invalid rows on read. Public edits change tags in order. | Keep public edits independent of content and encryption. Matching belongs here rather than in each protocol wrapper. |
| [Private edits and serializers](../../../crates/fava-nip51/src/lib.rs#L132-L168), 3 | `add_private_item`, `remove_private_item`, `edit_private`. The writer edits known rows, refuses unknown rows, and delegates pending content and final encryption to the draft. | Keep the unknown state and one row editor. It currently erases existing ciphertext on a no-op and serializes all rows for each single edit. |
| [Common matching](../../../crates/fava-nip51/src/lib.rs#L171-L191), 3 | `row_tag`, `row_matches`, `matches`. JSON rows use the ordinary tag parser, then share one prefix comparison with public rows. | Keep one comparison across encodings. The incoming bare-name branch conflicts with its stated narrow meaning. Unknown JSON remains retained. |

### fava-profile

| Source range | Operations and state examined | Judgment |
| --- | --- | --- |
| [Live profile query and winner](../../../crates/fava-profile/src/lib.rs#L17-L75), 3 | Trait and implementation of `profile`, plus `newest_profile`. The callback stores a candidate event, resets it on removal, and retains the native subscription through the live value. | The kind and field projection belong here. Keep native routing and lifetime. Winner selection already has a shared owner. |
| [Builder wrapper and conversion](../../../crates/fava-profile/src/lib.rs#L107-L168), 7 | `default`, two draft accessors, two event conversions, conversion into an ordinary builder, `tag_text`. | This owns the profile's two field encodings. Generic event shape and identity stay outside the wrapper. `NAMED_KEYS` is a second list of typed field names, alongside the reader and setter declarations. That matters for what is synchronized, as the earlier round-trip finding records. |
| [Generated field methods](../../../crates/fava-profile/src/lib.rs#L170-L199), 0 authored, 14 generated | Seven typed getters and setters delegate to `get` and `set`. NIP-05 is separate because its setter normalizes the supplied identifier. | Keep a single field writer, with typed names for meaningful profile fields. No separate field parser in bindings. |
| [Field operations, synchronization and display](../../../crates/fava-profile/src/lib.rs#L201-L319), 8 | `new`, `get`, `set`, `first_tag_text`, `synced`, `name_to_show`, `nip05`, `set_nip05`. One local draft keeps encoded tags and content. `synced` writes both on conversion. | The display fallback is a profile policy, with placeholder decisions left to the caller. Rebuilding the content object once per field is unnecessary. A tag and a JSON value can disagree on type as well as text, so preserve current winner semantics if simplifying. |
| [Feature bridge](../../../crates/fava-profile/src/uniffi.rs#L15-L75), 10 · [Swift method](../../../crates/fava-profile/swift/FavaProfile.swift) · [Swift live conformance](../../../crates/fava-profile/swift/LiveProfile.swift) | `uniffi_profile` and nine individual read getters delegate directly. `live!` holds the ordinary Rust live value. Public Swift `profile` forwards to a package-only binding. | Keep one Rust read and one public Swift entry. These calls add no independent value selection. The Swift surface is read-only by design. |

### fava-follows

| Source range | Operations and state examined | Judgment |
| --- | --- | --- |
| [Native query and event projection](../../../crates/fava-follows/src/lib.rs#L12-L75), 3 | Trait and implementation of `follows` and `followed_keys`. A kind-3 subscription maps supplied author values through the one row decoder. | The list kind and meaning of a followed key belong here. Native query settings, retargeting and relay choice remain with shared owners. Pure reading of an existing event serves callers that do not start a live subscription. |
| [Typed draft and edits](../../../crates/fava-follows/src/lib.rs#L103-L159), 9 | `default`, two draft accessors, two event conversions, `new`, `follow`, `unfollow`, conversion to an event builder. | Thin typed wrapper sets kind and creates canonical public-key rows. One add and remove rule is delegated to `fava-nip51`. No private edits, persistence, signing or rebasing added. |
| [Protocol-specific row policy](../../../crates/fava-follows/src/lib.rs#L161-L170), 1 | `followed_key` decodes only a lowercase hex `p` value, so parsed keys can be edited with the same canonical spelling. | The lower library parser permits uppercase hex. Reusing the permissive generic event mapping would change which rows follow and unfollow can address. The stricter read is a documented choice. |
| [Feature bridge](../../../crates/fava-follows/src/uniffi.rs#L10-L19), 1 · [Swift method](../../../crates/fava-follows/swift/FavaFollows.swift) | `uniffi_follows` converts one native query to `PublicKeyValues::Query`. The Swift method calls it without starting a separate follow query. | Keep native deferred query composition. Swift wrapper adds no read policy and exposes no separate list writer. |

### fava-simple-groups

| Source range | Operations and state examined | Judgment |
| --- | --- | --- |
| [Handle and kind declarations](../../../crates/fava-simple-groups/src/lib.rs#L21-L97), 3 | `new`, `id`, `relays`. Retains the nonempty group ID and ordered relay URLs; URL parsing is shared. Constants name group event purposes. | A group handle chooses hosts and has no request lifetime. The author deliberately keeps order and does not collapse duplicates. The scope owner converts the eventual relay selection to a set. |
| [Management drafts](../../../crates/fava-simple-groups/src/lib.rs#L99-L170), 12 | User put/remove, metadata edit, event delete, group create/delete, invite, pin update, join/leave, `management`, and `h_tag`. | One group tag writer supplies the common group identity to distinct management kinds. Keep role rows, invite codes, and pin ordering here. The result is a normal draft and the relay decides what is accepted. |
| [Publication receiver variants](../../../crates/fava-simple-groups/src/lib.rs#L173-L223), 6 | Trait, implementations for a single group, slice, array, vector, and `publish_groups`. Same helper supplies missing tags and all selected relays to the normal builder. | Receiver forms forward to the same policy. No custom publication state, separate signing, or extra scope owner. The union and ordinary start are already the chosen multi-group behavior. |
| [Pin and saved-group operations](../../../crates/fava-simple-groups/src/lib.rs#L225-L283), 7 | Two pin conversions and `tag`, group-content/list filter factories, `saved_simple_groups`, `simple_groups_saved_by`. | Protocol chooses `e` or `a` rows and carries saver attribution. A bare list filter, pure map, and composed live query are three layers of the same operation with different callers. Keep one row parser in the typed list. |
| [Typed list operations](../../../crates/fava-simple-groups/src/list.rs#L6-L96), 13 · [Draft and row operations](../../../crates/fava-simple-groups/src/list.rs#L99-L147), 9 | `default`, `new`, eight public/private group and relay edits, `groups`, `relays`, `rows`, draft accessors, four conversions, and three row helpers. | Keep row format and per-host identity here. Generic list edits and JSON stay in `fava-nip51`. A multi-host private edit currently rebuilds plaintext for each relay. Public and known decrypted rows assemble one view, with an intermediate owned vector. No measurements establish that read allocation is a bottleneck. |
| [Metadata reader](../../../crates/fava-simple-groups/src/metadata.rs#L6-L74), 1 · [Editor](../../../crates/fava-simple-groups/src/metadata.rs#L77-L189), 18 | `from_event` reads typed values and retains raw rows. Editor constructor, eleven setters, three row helpers, two draft accessors, conversion. | Typed fields serve display, while raw rows preserve unreadable and unknown inputs for editing. No mutable second state engine. Metadata edit's group tag preparation makes it a valid ordinary draft. Publishing any draft also checks it names the selected group, a different entry path. |
| [Content and current metadata reads](../../../crates/fava-simple-groups/src/reads.rs#L17-L49), 3 · [Role-state lookup and decoders](../../../crates/fava-simple-groups/src/reads.rs#L51-L128), 5 | `content_subscribe`, `metadata`, `metadata_query`, `admins`, `members`, `simple_groups_on`, admin and member projections. | Scope fixes selected relays and the native query chooses order and lifetime. Keep signer attribution and administrator role rows with this protocol. The plain member decoder repeats a shared mapping. Filter configuration can discard the group constraint. |
| [Attributed group discovery and composition](../../../crates/fava-simple-groups/src/composition.rs#L10-L62), 4 · [Metadata and content composition](../../../crates/fava-simple-groups/src/composition.rs#L64-L104), 4 | Admin/member entry points, per-host discovery, state event mapping, two trait methods and implementations. | Same state decoder serves both relationship kinds. Discovery needs a group per selected host and named person, different from a single-group role table reporting the author. Normal query and feed machinery owns changes. Identical group metadata can open once per attribution. |
| [Feature bridge](../../../crates/fava-simple-groups/src/uniffi.rs#L11-L69), 8 · [Swift live conformance](../../../crates/fava-simple-groups/swift/LiveSimpleGroupMetadata.swift) | Group constructor, ID, metadata, content subscription, publication, join draft and two metadata fields. `live!` projects the existing Rust live value. | The Swift closure configures kinds and a limit on the ordinary filter, preserving the group restriction. Join creates a draft, while publish returns the same native builder and starts nothing. This is a partial Swift surface. |

## Where the work is used

| Actual path | Boundary checked |
| --- | --- |
| `fava-repl` follows and saved-list bindings | The terminal invokes typed methods through its command adapter. It does not edit raw list rows or run a second encryption path. [Follows binding](../../../examples/fava-repl/modules/fava_follows/mod.rs#L17-L97) · [Group list binding](../../../examples/fava-repl/modules/fava_simple_groups/lists.rs#L25-L83) |
| `fava-repl` related-group command | Builds attributed rows through the shared reads and unions the relationships before metadata and feed. Neither standalone role API initiates a competing group feed. [Command](../../../examples/fava-repl/commands/simple-groups-followed.fava#L1-L11) · [Group bindings](../../../examples/fava-repl/modules/fava_simple_groups/queries.rs#L20-L118) |
| `fava-showcase-native` and Swift showcase | Swift calls the generated profile and follows wrappers. A row chooses when to observe a profile but uses `fava-profile` for its display name. [Swift consumers](../../../examples/fava-showcase/ios/Sources/Tabs.swift#L116-L151) · [Follow filter](../../../examples/fava-showcase/ios/Sources/Tabs.swift#L12-L22) |
| `fava-groups-native` and group screen | Holds the ordinary metadata read as a live source and uses ordinary publication progress after composing `SimpleGroupPublish`. The app does not encode `h` or choose relay scope itself. [Metadata reader](../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L13-L24) · [Publication](../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L201-L218) |
| Shared owners | Draft values use `fava-event-builder`; profile selection works over `fava-observations` through normal subscription callbacks; group metadata orders normal query results. `fava-scope` deduplicates relays after the group has expressed its selection. [Builder](../../../crates/fava-event-builder/src/lib.rs#L569-L607) · [Profile](../../../crates/fava-profile/src/lib.rs#L46-L75) · [Group metadata](../../../crates/fava-simple-groups/src/reads.rs#L30-L49) · [Relay selection](../../../crates/fava-scope/src/lib.rs#L140-L155) |

## Verification and open scope

- Fresh Bazel tests passed all **nine** targets for the four crates, including the group management
  scenarios. A second fresh run with `--//:uniffi` passed all **seven** targets for
  `fava-profile`, `fava-follows`, and `fava-simple-groups`. This covers Rust-side bridge code.
  The handwritten Swift files were inspected. No new Swift device test was run.
- The temporary list probe used only public interfaces and asserts the behavior it observed.
  The other new findings come from source inspection. Existing cases cover application of private
  edits in order, public-only ciphertext retention, relationship composition, group management,
  and profile lifetime. They do not establish timings or one logical metadata child for each
  equal group. [List tests](../../../crates/fava-nip51/src/tests.rs#L152-L202) ·
  [Related-group composition test](../../../crates/fava-simple-groups/src/tests/composition.rs#L130-L232) ·
  [Group management scenarios](../../../crates/fava-simple-groups/tests/features/management.feature) ·
  [Live profile tests](../../../crates/fava-profile/src/live_tests.rs#L98-L156)
- The earlier docs-only follow and profile mismatches still stand. Relay-specific current group
  versions remain deferred, and app protocol wrappers deliberately contain no second replacement
  engine. [Follows guide](../../primitives-and-protocols/follow-guide-teaches-removed-calls.md) ·
  [Profile dependency guide](../../primitives-and-protocols/profile-design-omits-live-reading.md) ·
  [Ruling on group reads](../../../docs/specs/protocols.md#L1067-L1087)
