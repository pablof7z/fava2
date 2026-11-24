# Profile reading repeats the rule for choosing the newest event

**Confirmed duplication.** A profile subscription already asks for the current profile event.
`fava-profile` then holds its own winner and compares each incoming event against it. Its comparison
prefers the larger identifier when timestamps tie. The event specification chooses the smaller
identifier in that case. The shared event path normally sends one selected version, so code
inspection establishes the competing rule. It does not establish a visible wrong profile today.
[Profile selection](../../crates/fava-profile/src/lib.rs#L46) ·
[Shared event rule](../../docs/specs/events.md#L1444) ·
[Profile subscription design](../../docs/specs/profile.md#L92)

**Advice.** Have `fava-profile` turn the selected event into a profile. Use the shared read path to
choose the event, as the group metadata flow already does. If a current-event helper is missing,
put it where subscriptions are assembled so other protocol readers can use it. Verify equal-time
replacement and removal through the public profile call. This serves principles II and III.
[Group metadata read](../../crates/fava-simple-groups/src/reads.rs#L30)
