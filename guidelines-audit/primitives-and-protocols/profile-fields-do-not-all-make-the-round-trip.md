---
audit_concern: Contract
---

# A custom profile field can be readable but absent from the saved content

The profile draft says all fields go into content and tags, but it copies tag-only values into
content for eight named fields. A generic `theme` tag remains readable and is preserved as a
tag, yet is absent from rendered content. Specify which incoming tags count as profile fields
before widening the conversion.

[User request](../../docs/specs/profile.md#L44) ·
[Declared conversion](../../crates/fava-profile/src/lib.rs#L141) ·
[Scope-limited copying](../../crates/fava-profile/src/lib.rs#L247) ·
[Test with a custom tag](../../crates/fava-profile/src/lib.rs#L511)
