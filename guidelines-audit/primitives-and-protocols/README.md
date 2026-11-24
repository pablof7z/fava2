# Shared tools and protocol features

These findings cover the pieces an app uses to build events, observe changing values, sign or
decrypt content, and work with profiles, follows, groups and lists. The constitution asks each
piece to own its own rule and reuse the ordinary library operation for the rest.

## Changes an app can see

- [Replacing a list's content leaves its private items behind](list-content-and-private-rows-can-disagree.md)
- [A bare tag name can remove unrelated list entries](a-tag-name-can-remove-a-whole-list-section.md)
- [A group read can lose the group it was asked to read](group-read-can-lose-its-group.md)
- [A custom profile field can be readable but absent from the saved content](profile-fields-do-not-all-make-the-round-trip.md)

## Competing owners and limits on shared behavior

- [Profile reading repeats the rule for choosing the newest event](profile-chooses-its-own-newest-event.md)
- [Two readers can ask the signer to decrypt the same content](a-cache-miss-can-decrypt-the-same-content-twice.md)
- [Concurrent writes can share the same unfinished cache file](cache-writers-share-a-temporary-file.md)
- [Live reads cannot turn separate writes into one change](live-values-cannot-group-independent-writes.md)

## Guides that disagree with the current library

- [The profile design still describes a module without live reading](profile-design-omits-live-reading.md)
- [The follows design teaches an earlier way to read and publish](follow-guide-teaches-removed-calls.md)
- [The event draft guide gives two answers for explicit null values](json-draft-defaults-disagree.md)
- [The live-value spec tells readers opposite things about copied waits](live-signal-clones-disagree-in-the-spec.md)
- [The signer guide still says encryption is missing](signer-guide-still-says-encryption-is-unbuilt.md)

The inspection included the shared event and key types in `fava-primitives`, event drafts in
`fava-event-builder`, `fava-live`, the shareable reference and key export codecs `fava-nip19` and
`fava-nip49`, `fava-nip51`, `fava-signer`, `fava-signer-local`, `fava-encryption-store`,
`fava-encryption-store-fs`, `fava-profile`, `fava-follows`, and `fava-simple-groups`.
The shareable-reference encoder uses the ordinary event coordinate, and the encrypted key codec
can hand raw bytes to the ordinary local signer import. These examples support the existing
ownership split. The findings come from source inspection.
[Reference encoding](../../crates/fava-nip19/src/lib.rs#L140) ·
[Key export and import](../../docs/specs/nip49.md#L69)
