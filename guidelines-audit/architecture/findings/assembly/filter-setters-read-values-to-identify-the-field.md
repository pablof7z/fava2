# A filter reads values just to identify the field being set

**Confirmed from source.** A filter field has a known identity when its setter is called. The
setter builds a live value, then takes a snapshot and asks the resulting value for its identity.
For a live author set, this means evaluating the supplied live view, unioning the values and
wrapping them to discover the fixed identity `Authors`. For plain values the same path takes a
snapshot of an already known field. This runs before any query or subscription starts. It does
not start a nested query; those parts are deferred separately.
[Field identity](../../../../crates/fava/src/filter.rs#L123-L150) ·
[Setter preparation](../../../../crates/fava/src/filter.rs#L195-L235) ·
[Typed setters and custom tags](../../../../crates/fava/src/filter.rs#L288-L358) ·
[Live value conversion](../../../../crates/fava/src/values.rs#L37-L47)

**Keep or cut.** Pass the field identity from the setter and construct its value without reading
its inputs to discover the schema. Keep typed tags and corresponding custom tags on the same
identity so replacing either still replaces the same field. No runtime cost or app effect was
measured here.
