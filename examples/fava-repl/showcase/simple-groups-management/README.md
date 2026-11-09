# Simple-group management and saved lists

One event is published into two group handles on two ordinary relays. Independent content
reads require that same event back over both connections. Native drafts cover the management
operations; member and metadata requests require accepted answers and are signed by the newly
generated fixture user.

The saved-list flow publishes public and encrypted rows, reads the event with a separate cache,
decrypts it through the logged-in signer, then edits both halves. It checks relay acceptance,
cross-client readback, ciphertext preservation during public-only edits, typed decrypted rows
and retention of an unrelated tag.

Use the ordinary fixture profile with `relay={relay}` and `fallback={fallback}`. The metadata
capture path defaults to the sibling content showcase's fixture. The original capture is
verified before decoding; metadata edits are new fixture-user requests with their own signatures.
The ordinary relays record requests but do not enforce NIP-29 authorization or apply management
actions to group state.
