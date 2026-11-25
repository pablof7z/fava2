# Lists, profiles, follows, and groups

## Findings

- [An unchanged private list needs encryption again](../findings/protocols/unchanged-private-list-is-reencrypted.md)
- [One private group edit serializes every intermediate list](../findings/protocols/private-group-edit-serializes-every-intermediate-list.md)
- [Saving a profile rebuilds its JSON for each field that needs a tag](../findings/protocols/profile-save-rebuilds-the-json-for-each-field.md)
- [Two group member reads repeat the public-key row rule](../findings/protocols/group-member-reads-repeat-public-key-parsing.md)
- [Several people can cause separate metadata reads for the same group](../findings/protocols/same-group-opens-metadata-once-per-person.md)

## Ownership

- `fava-nip51` handles public and encrypted list edits and delegates draft construction, signing, and encryption. [List code](../../../crates/fava-nip51/src/lib.rs) · [Draft trait](../../../crates/fava-event-builder/src/lib.rs#L529-L543)
- `fava-profile` maps observed events to profile fields. `fava-follows` builds its typed list and read operations over common list and subscription behavior. [Profile reads](../../../crates/fava-profile/src/lib.rs#L46-L75) · [Follows](../../../crates/fava-follows/src/lib.rs)
- `fava-simple-groups` owns group filters, management drafts, state projection, and related-group composition. Ordinary subscriptions and publications own relay work. [Group reads](../../../crates/fava-simple-groups/src/reads.rs) · [Group composition](../../../crates/fava-simple-groups/src/composition.rs) · [Group Swift consumer](../../../examples/fava-groups/ios/Sources/GroupScreen.swift)
- The terminal and Swift apps invoke the typed operations. [Swift profile](../../../examples/fava-showcase/ios/Sources/Tabs.swift#L116-L151) · [Group management scenarios](../../../crates/fava-simple-groups/tests/features/management.feature)

## Verification and open scope

Scoped Bazel tests passed in default and Swift-enabled Rust configurations. The public list exercise reproduced re-encryption after an unchanged edit. The other findings are source-based. Device behavior and relay-specific version selection remain open. [Group read scope](../../../docs/specs/protocols.md#L1067-L1087)
