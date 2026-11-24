# A publication can finish without reaching any relay

**Confirmed behavior, with an open product distinction.** With no installed routers and no
explicit destination, the library accepts a publication even though no component can choose a
relay. The user asked for an immediate error when no send can happen. The specification and the
error name promise a check for a delivery path, but the code only checks whether the scope allows
routing, even when no router has been installed.

Consider constructing `Fava` with an empty router list and publishing an already signed event
with the default settings. The scope allows routing, so admission saves and emits the event.
An empty router list immediately finishes with no destinations. The publication then has no
work and no relay answer. This differs from a configured router still looking for a destination.
[Human decision](../../docs/specs/publications.md#L890)
[Path check](../../crates/fava-scope/src/lib.rs#L199)
[Admission](../../crates/fava-publications/src/lib.rs#L637)
[Routing completion](../../crates/fava-routing/src/lib.rs#L323)
[Terminal state](../../crates/fava-publications/src/lib.rs#L161)
[Delivery exit](../../crates/fava-publications/src/lib.rs#L992)

## Advice

Apply the immediate error to the proven empty setup while preserving the distinction between no
possible route and discovery still in progress. Ask what a caller should see when configured
discovery finishes empty only if the existing decisions do not settle it. Check both examples
through the ordinary publish operation. This respects Constitution I and IV.
