# The group app can label a stopped post as refusal

The iPhone group app says “Relay did not accept” whenever delivery ends with no acceptance.
The library treats an app stopping delivery as one way delivery can end. Supposing a post is
stopped before any relay replies, the label reports a relay decision that the library never
received. The same screen says “Waiting for relay” while neither condition holds, even when
the library has recorded a signing failure and no relay can receive an unsigned post.
[Group publication sheet](../../examples/fava-groups/ios/Sources/GroupScreen.swift#L218)
[Definition of ended delivery](../../crates/fava-publications/src/lib.rs#L161)
[Signature state](../../crates/fava-publications/src/lib.rs#L253)

The current group example uses a local signer and tests a genuine refusal by checking the
relay's answer as well as the heading. It does not offer a stop control on that sheet. Those
tests establish the exercised cases while leaving this presentation rule unchanged.
[Group app setup](../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L88)
[Refusal test](../../examples/fava-groups/ios/UITests/FavaGroupsUITests.swift#L71)

**Advice.** Make the screen distinguish the relay's actual answer, a signing failure, an
app-initiated stop and delivery still in progress. Use the facts `fava-publications` provides.
If the app cannot make that distinction cleanly in Swift, improve the library's public operation.
Principles II and III give those facts one owner.
