# The event draft guide gives two answers for explicit null values

**Confirmed documentation conflict.** The event draft specification and input API say a JSON
`null` leaves a field unset. The code applies that behavior to optional fields such as the event
kind, while it reads tags and content as a list and a string. Supplying `null` for either one
returns an error. Omitting those fields succeeds and uses defaults. The public serialized output
shows the defaults explicitly as `[]` and `""`.
[Parsing rule in the spec](../../docs/specs/event-builder.md#L197) ·
[Public parser](../../crates/fava-event-builder/src/lib.rs#L263) ·
[Exact output test](../../crates/fava-event-builder/src/tests.rs#L161)

**Advice.** State exactly which fields use `null` and which use empty values. If explicit `null`
should mean “take the default” for tags and content, implement that behavior in the same parser
and check it through the public constructor. Keep typed and JSON drafts going to the same
finalization operation. This concerns principles III and IV.
