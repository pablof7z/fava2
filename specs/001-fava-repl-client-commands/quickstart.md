# Validate the workflow

Start the [group showcase](../../examples/fava-repl/showcase/simple-groups-chat/README.md) using the normal `tools/fava-repl` launcher and a dedicated NIP-29 relay. Use two independent signed-in clients.

1. Select the fixture relay, list groups and create a group. Join from the other identity or add its public key through `/invite $alice`. Check the outcome through the relay.
2. Start `/chat` and type a draft without submitting. Send two messages from the other identity. Both messages should appear while the draft and cursor stay intact.
3. Submit a line containing a literal `#` and `$alice`. Check that the independent participant observes the content exactly once.
4. Submit `/chat stop`. Confirm that the ordinary prompt and variable bindings return and the chat read releases its relay demand. Repeat after a send-handler error.

Run the ordinary-relay terminal integration test with `tools/bazelw test //examples/fava-repl:simple_groups_chat_terminal`. Use an enforcing NIP-29 relay for membership and publication-policy evidence. [Dedicated relay reference](../../docs/measurements/nip29-iphone-proof.md)

## Verified on 2026-11-24

The terminal exerciser passed with the optimized launcher and a disposable local Croissant relay.
Two signed-in clients created, discovered and joined the group. A typed `/invite $alice` produced
the third member. The owner received two messages while editing a draft. A subsequent cursor edit
was preserved, and an independent relay read returned the exact sent text once. Both sessions
closed their group reads on `/chat stop`, returned to the normal prompt and exited on EOF.
