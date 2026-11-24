# Three crates decode the same event tags

**Confirmed duplicate rule.** `fava-primitives`, `fava-routing` and `fava-signer` each read an
event's lowercase `p` tags and parse their values as public keys. The extraction rule is the
same. Each caller has a different use for the result: all keys in order, a unique set for sending,
or the first usable key for decrypting a message.

Consequently a change to what counts as a usable tag can take effect for reads, routing and
decryption at different times. The separate routing and signing decisions are valid. The copying
begins earlier, in reading and decoding the tag. Filtering a read by `#p` has a different input
shape and is outside this finding.
[Public-key extraction](../../crates/fava-primitives/src/mapping.rs#L26)
[Routing recipients](../../crates/fava-routing/src/lib.rs#L62)
[Signing peer](../../crates/fava-signer/src/lib.rs#L120)

## Advice

Keep one extraction operation in `fava-primitives` and let each consumer select the result it
needs. Preserve the signer's ability to take the first key without reading the remaining tags.
Constitution II and III favor a common fact with distinct uses.
