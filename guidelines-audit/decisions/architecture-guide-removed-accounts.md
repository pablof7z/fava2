# The architecture guide teaches a removed account component

The architecture overview explains library startup by constructing `FavaAccounts` and opening
`fava-events` over the publications object. The former crate was deleted and the signer follows
the operation's scope. Current assembly creates the event owner over the event cache and connects
it to the publication owner. The guide also says that fava2 is solely a client library, while
the later explicit direction is to keep the primitives useful for making relays. An app writer
following the guide would start with a missing type and the wrong ownership map.
[Startup guide](../../docs/internals/architecture-overview.md#what-favanew-does-in-order) ·
[Current startup](../../crates/fava/src/lib.rs) · [Scope and signer](../../docs/specs/signer.md) ·
[Product direction](../../docs/specs/product.md#design)

**Advice.** Point readers to the current owning specifications wherever the older guide is
presented as current. Full guides were paused in the local loose-ends pad. A clear date and
warning on the old guide would protect readers while keeping that publishing decision intact.

**Local evidence.** `pads/loose-ends`, revision 120, says guide work “stays paused until Pablo
asks to restart it.”
