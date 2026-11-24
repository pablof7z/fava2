# Three fixture relays maintain copies of their WebSocket reader

**Confirmed duplication with distinct fixture jobs.** One fixture gives reads an unusual answer,
one refuses or silently consumes publications, and one closes after receiving an event. Those
behaviors need separate names. To get to each behavior, three scripts separately parse the same
upgrade request, compute the accept value, and decode the same WebSocket frame shape. The first two
handshake bodies are identical. Their readers have already diverged: two accept unmasked input,
only the closing fixture answers pings, and only one of the other readers uses a loop to skip
non-text frames. A small change to what counts as an actual received frame now has three places
to consider.
[Read fixture](../../../../examples/crates/e2e-support/live/run-scripted-relay.py#L24-L111) ·
[Publication fixture](../../../../examples/crates/e2e-support/live/run-publication-relay.py#L17-L107) ·
[Closing fixture](../../../../examples/crates/e2e-support/live/run-post-handshake-close.py#L16-L107)

The closing fixture intentionally requires a masked Nostr event before closing. The publication
fixture must consume the event without inventing an acknowledgement in its silence mode. Keep
those requirements visible if the lower-level framing becomes shared.
[Expected fixture distinctions](../../../../examples/crates/e2e-support/live/README.md#L42-L75)

**Advice.** Use one small fixture-owned implementation for the common upgrade and frame reading,
or a single existing fixture-only server dependency if it can express the controlled closes.
Leave what each fixture does after receiving a message in its scenario. The client transport in
`fava-transport-websocket` has a different job and should not own these test-only server behaviors.
