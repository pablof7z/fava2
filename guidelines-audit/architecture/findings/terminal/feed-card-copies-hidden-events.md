# The feed card copies history it will not draw

**Source-confirmed.** The card's hold-back rule uses a position in the feed's existing newest-first
list. Computing that position also copies every remaining event handle into a new vector. The
collapsed chip asks only for a count and discards the vector. An expanded card calls the same
operation for its height, chip, and drawing in one screen pass. Drawing uses at most ten events.
[Feed hold-back rule](../../../../examples/fava-repl/modules/fava_feed/held.rs#L23-L62) ·
[Count reads the same full result](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L167-L184) ·
[Card limit and rendering](../../../../examples/fava-repl/modules/fava_feed/feed_card.rs#L22-L25) ·
[Chip, height, and drawing](../../../../examples/fava-repl/modules/fava_feed/feed_card.rs#L64-L113) ·
[Screen frame preparation](../../../../examples/fava-repl/src/screen.rs#L667-L686)

**Advice.** Keep the reveal rule in the card. Return the held-back count and visible position
from that rule. Use the native feed snapshot as the backing list and copy only the handles the
draw needs. Establish the reduction with a large local list before claiming a latency gain.
