# Relay authentication is described as available

**Confirmed capability gap and conflicting documentation.** The user specified that the app
decides whether to authenticate and that exchange occurs on the connection that needs it.
Several current design sections describe the challenge, decision and resulting send as available.
The code recognizes the challenge as an unsupported message and drops it. `Fava::new` accepts no
authentication policy.

An app can send and read at relays that allow those operations without an account proof. At a
relay that requires proof, the documented authentication path cannot run. The authentication
specification itself partly acknowledges that NIP-42, the relay authentication protocol, is
unbuilt. The same section still says `Fava` takes one policy and that a default decline exists.
[Human requirements](../../docs/EXPLICIT_REQUIREMENTS.md#L735)
[Current design wording](../../docs/specs/authentication.md#L703)
[Open work and stale status](../../docs/specs/authentication.md#L760)
[Publication design wording](../../docs/specs/publications.md#L1832)
[Decoder](../../crates/fava-relay/src/wire.rs#L144)
[Library setup](../../crates/fava/src/lib.rs#L178)

## Advice

Report it as unbuilt in the descriptions a caller reads. Keep the user's policy and connection
decisions as requirements and mark still-open details explicitly. When the feature is taken up,
keep the account decision at the app's policy and the exchange with the relay connection.
Constitution I applies to visibility of unfinished work as well as to the behavior itself.
