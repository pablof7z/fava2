# A bare tag name can remove unrelated list entries

**Confirmed by source.** The list specification says a row containing only a tag name, such as
`["p"]`, matches only an identical row. The shared add and remove code makes an exception when the
stored row is short, but the first check still accepts a short row supplied by the caller. The
rule is therefore different depending on which side supplies the bare name. Both public and
private edit operations use it.
[Matching rule in the spec](../../docs/specs/nip51.md#L152) ·
[Public and private edits](../../crates/fava-nip51/src/lib.rs#L113) ·
[Shared comparison](../../crates/fava-nip51/src/lib.rs#L181)

For example, removing `["p"]` is supposed to remove that stray row. It can also remove
`["p", alice]` and `["p", bob]`.

**Advice.** Make the list's one matching rule agree with the stated rule on both sides of the
comparison. Check the two argument orders through public and private edits. Keep any deliberate
bulk removal separate and explicit if the user asks for it. This concerns principles III and IV.
