# The terminal can show a success mark when no relay was asked

The terminal's publication card shows a green check when delivery has ended and the accepted
reply count equals the reply count. For a completed publication with no destinations or answers,
both counts are zero and the card reads `✓ 0/0`. The library can reach that finished state with
no sends. The check mark implies a delivery the record does not establish. This follows directly
from the two branches in source. The audit did not render this card against a running relay.
[Terminal display rule](../../examples/fava-repl/modules/fava_publications/publication_card.rs#L236)
[How the counts are computed](../../examples/fava-repl/modules/fava_publications/publication_card.rs#L43)
[Delivery end rule](../../crates/fava-publications/src/lib.rs#L161)
[No destination finding](../connections-and-delivery/publication-with-no-destination.md)

**Advice.** Show that no relay was asked and make the success mark depend on at least one actual
acceptance. Keep the separate product decision about whether zero destinations should be allowed
with `fava-publications`. Principle II applies to the fact of acceptance.
