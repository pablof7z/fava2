# Validate the proposed workflow

After implementation, start a group showcase using the normal `tools/fava-repl` launcher and a dedicated NIP-29 relay. Use two independent signed-in clients.

1. Select the fixture relay, list groups and create a group. Join from the other identity or add its public key through the proposed `/invite $alice` path. Check the outcome through the relay.
2. Start `/chat` and type a draft without submitting. Send two messages from the other identity. Both messages should appear while the draft and cursor stay intact.
3. Submit a line containing a literal `#` and `$alice`. Check that the independent participant observes the content exactly once.
4. Submit `/chat stop`. Confirm that the ordinary prompt and variable bindings return and the chat read releases its relay demand. Repeat after a send-handler error.

Use a local ordinary relay for deterministic terminal input and redraw checks. Use an enforcing NIP-29 relay for membership and publication-policy evidence. [Existing dedicated relay proof](../../docs/measurements/nip29-iphone-proof.md)
