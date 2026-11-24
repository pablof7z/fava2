# Replacing a list's content leaves its private items behind

**Confirmed by source.** A private list holds both the raw encrypted content and any decoded
private rows. The ordinary draft setter replaces the raw content, and the specification explicitly
says to leave the decoded rows alone. Private reads and later edits then use the old rows. A caller
can see one list and publish another, or replace the newly supplied content with older rows while
making a later private edit.
[List contract](../../docs/specs/nip51.md#L137) ·
[Draft content setter](../../crates/fava-event-builder/src/lib.rs#L569) ·
[Private item read and edit](../../crates/fava-nip51/src/lib.rs#L107)

For example, a decrypted list shows Alice. Replacing its encrypted content does not change the
private items reported by the draft. Adding Carol next builds new encrypted content from Alice
and Carol, with no basis for knowing what the replacement contained.

**Advice.** Give the list one authoritative view of its private section. Replacing raw content
should invalidate known rows, or list drafts should keep that operation outside the typed edit
surface. Keep conversion to the ordinary event builder for apps that want raw edits. This is an
ownership problem under principle II even though the current split is documented.
