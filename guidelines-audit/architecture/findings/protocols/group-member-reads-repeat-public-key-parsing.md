# Two group member reads repeat the public-key row rule

**Confirmed duplicate.** `SimpleGroup::members` scans the event's `p` rows, parses each row's
first value as a hex public key, and adds the event signer to each result. The related-group
query already uses `fava-primitives::public_keys` to perform the same scan and parse. Its own
mapping attaches the group and preserves which person was named, a different job. The shared
decoder and the hand-written member reader both preserve order and duplicates and both accept
the same hex accepted by `PublicKey::from_hex`.
[Direct member query](../../../../crates/fava-simple-groups/src/reads.rs#L70-L87) ·
[Manual decoder](../../../../crates/fava-simple-groups/src/reads.rs#L120-L128) ·
[Related-group decoder](../../../../crates/fava-simple-groups/src/composition.rs#L50-L61) ·
[Shared decoder](../../../../crates/fava-primitives/src/mapping.rs#L26-L35)

**Keep or cut.** Reuse the shared decoder for direct member reads and keep signer attribution
in `fava-simple-groups`. The administrator reader needs the rest of each `p` row for roles, so
it still needs a row-level operation. Follows deliberately require lowercase hex to agree with
list editing. These two cases have different requirements from a plain member list.
[Administrator roles](../../../../crates/fava-simple-groups/src/reads.rs#L102-L118) ·
[Follows matching decision](../../../../docs/specs/protocols.md#L1015-L1021) ·
[Related repeated public-key decoding](../../../connections-and-delivery/public-key-tag-parsing.md)
