# Relay notices stop at the decoder

**Confirmed missing behavior.** The user asked for apps to see the text a relay sends in a
`NOTICE` message. `fava-relay` decodes the message, and `fava-transport-websocket` passes the
decoded value to `fava-relay`. The relay's dispatch has no `Notice` arm and no notice accessor.
The terminal can display notice text through the optional raw traffic monitor, which requires
the caller to attach to the current transport connection and parse the text. A regular app
using the relay's public state and request operations cannot see the notice there.
[User decision](../../../../docs/EXPLICIT_REQUIREMENTS.md#L1143-L1154) ·
[Promised operation](../../../../docs/specs/relays.md#L1277-L1279) ·
[Decoder](../../../../crates/fava-relay/src/wire.rs#L221-L228) ·
[Dispatch](../../../../crates/fava-relay/src/relay.rs#L1404-L1465) ·
[Terminal raw display](../../../../examples/fava-repl/modules/fava_relay/traffic.rs#L130-L155)

**Advice.** Put app-facing notices on the ordinary relay path that already receives the
decoded message. Keep raw monitoring for diagnostics. Confirm the current delivery and
connection-demand requirements before reviving the old stream design.
