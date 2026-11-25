# Primitives and protocols

## Event construction and profile selection

- [Profile reading chooses the newest event twice](profile-chooses-its-own-newest-event.md)
- [Raw content and private list rows can disagree](list-content-and-private-rows-can-disagree.md)
- [A bare tag can remove unrelated entries](a-tag-name-can-remove-a-whole-list-section.md)
- [A group read can lose its group filter](group-read-can-lose-its-group.md)
- [Custom profile fields can stay outside saved content](profile-fields-do-not-all-make-the-round-trip.md)
- [JSON null and omission differ for tags and content](json-draft-defaults-disagree.md)
- [The profile design omits the live read](profile-design-omits-live-reading.md)
- [The follows guide teaches removed calls](follow-guide-teaches-removed-calls.md)

## Live state and decryption

- [Live views cannot group independent writes](live-values-cannot-group-independent-writes.md)
- [Copied change cursors retain a pending wake](live-signal-clones-disagree-in-the-spec.md)
- [Concurrent cache misses can ask the signer twice](a-cache-miss-can-decrypt-the-same-content-twice.md)
- [Cache writers share a temporary file](cache-writers-share-a-temporary-file.md)
- [The signer guide reports working encryption as absent](signer-guide-still-says-encryption-is-unbuilt.md)
