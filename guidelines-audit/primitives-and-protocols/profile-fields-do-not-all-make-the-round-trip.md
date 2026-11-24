# A custom profile field can be readable but absent from the saved content

**Confirmed behavior with a scope question.** The user asked for generic reads and writes and for
profile fields to be read and written as both content and tags. The public description of draft
conversion says every field goes into both. The code copies existing content keys into tags, but
copies tag-only keys into the content only for eight named fields. A test explicitly expects an
unknown tag to survive in tags without appearing in the content. The numbered design describes
that narrower behavior.
[User request](../../docs/specs/profile.md#L44) ·
[Declared conversion](../../crates/fava-profile/src/lib.rs#L141) ·
[Scope-limited copying](../../crates/fava-profile/src/lib.rs#L247) ·
[Test with a custom tag](../../crates/fava-profile/src/lib.rs#L511)

For example, the generic reader can return `theme` from a tag, yet converting that profile into an
event preserves the tag while leaving `theme` out of the content.

**Advice.** Confirm which incoming tags count as generic profile fields. Keeping unrelated or
unrecognized tags verbatim may be correct. Publish one accurate contract about which values the
library copies and why. Do not introduce a separate export path to compensate. This serves
principles I and III.
