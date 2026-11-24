# A fixed wake cursor rebuilds its inputs after each wake

**Confirmed from source.** A cursor created from a single ordinary live value already has one fixed
source and no collected dependencies. Waiting boxes one future per input. After a wake, it runs
the same refresh as a dynamic cursor. That refresh iterates and clones the fixed receivers into
a new map even though their membership cannot change. Static multi-source cursors do the same
work. The direct `Live::changed` source path uses the existing receiver directly, so two ways of
waiting for the same source have different internal costs. Dynamic cursors need their membership
refresh. A fixed cursor has no such decision to make.
[Fixed construction](../../../../crates/fava-live/src/lib.rs#L640-L666) ·
[Refresh and wait](../../../../crates/fava-live/src/lib.rs#L675-L762) ·
[Direct wait](../../../../crates/fava-live/src/lib.rs#L981-L988)

Actual callers use a separate cursor to arm a wake before taking a snapshot, including
`fava-subscriptions` when following the input filters or the current route. The paths give those
callers the same no-payload wake. This is a source-confirmed allocation and traversal difference.
Its wall-clock cost is unmeasured.
[Read setup](../../../../crates/fava-subscriptions/src/lib.rs#L553-L592) ·
[One change signal contract](../../../../docs/specs/live-values.md#L501-L511)

**Keep or cut.** Avoid retargeting when there are no dynamic descriptions to retarget. Keep the
same pending-wake, cancellation, and copied-cursor behavior. Consider a direct receiver wait
for the one-input case only if it simplifies the common implementation without adding a second
change protocol.
