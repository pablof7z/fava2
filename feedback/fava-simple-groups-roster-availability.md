# Preserve NIP-29 roster availability in fava-simple-groups

## Consumer workflow

infra-monitor lists the members of one configured NIP-29 group on Mac and iPhone.
It joins kind `1555` reports to that list by author key. A member appears before
its first report and disappears when the relay removes it from the roster. The
user said “if a monitor's pubkey is part of the member list then it shows up” and
“just trust the relay”. The app needs to distinguish an available empty roster
from an unavailable roster so a failed read does not look like all members left.
See infra-monitor’s [specification](../../infra-monitor/specs/001-nostr-infrastructure-monitoring/spec.md),
FR-002 and FR-011.

## Current behavior

Starting at Fava2 commit `c64ee03461482d69496d41177706125446d9accd`, use the
public typed query for one selected relay:

```rust
let group = SimpleGroup::new(group_id, [relay_url])?;
let queries = group.members(&fava);
let (_, query) = &queries[0];
let roster = query.clone().start().live();
let snapshot = roster.snapshot();
```

`SimpleGroup::members` transforms each matching kind `39002` event into one
`(relay_pubkey, member_pubkey)` tuple per valid `p` row. The first key is the
roster event's `pubkey`. The live value carries those tuples.
It has no value for the roster event itself or the result of completing the read.
[Group query and member projection](../crates/fava-simple-groups/src/reads.rs#L70)
[Live query result](../crates/fava/src/live_query.rs#L423)

To reproduce, use a fresh reader with a responsive relay fixture in two cases.
First return a valid relay-signed kind `39002` with the matching `d` tag, no `p`
tags, and EOSE. Then use a fresh reader and return EOSE without a roster event.
The current projection yields the same empty set in both cases. This follows
directly from the projection and is also documented by fava-simple-groups.
[Typed roster documentation](../crates/fava-simple-groups/README.md#read-members-and-administrators)

The consumer would need another protocol read to recover this information. An
ordinary Fava subscription exposes EOSE and CLOSED, but the consumer would need
to select the kind and group identifier and decode the roster itself. NIP-29
allows a relay to omit or restrict kind `39002`, so ending a query without a
roster is a normal case the library can expose.
[Subscription callbacks](../crates/fava/src/lib.rs#L721)
[NIP-29 member-list semantics](https://github.com/nostr-protocol/nips/blob/master/29.md#group-metadata-events)

## Comparable consumer API

nostr-tools exposes `fetchGroupMembersEvent` for the selected group on a relay.
It reports an error if the roster event is missing. Its separate
`parseGroupMembersEvent` returns a list, which can be empty for a valid event
with no member rows. That gives consumers the distinction without assembling
their own NIP-29 filter or parser.
[nostr-tools NIP-29 API](https://jsr.io/@nostr/tools/doc/nip29)
[nostr-tools implementation](https://github.com/nbd-wtf/nostr-tools/blob/master/nip29.ts)

## Resolution and verification

Expose a group roster read that preserves the distinction between an available
snapshot with zero or more members and a roster currently unavailable. Use
fava-simple-groups for roster semantics and the ordinary subscription lifecycle
for read progress. The consumer should be able to keep a last-known roster
separate from a current one as the selected relay reconnects. The exact API shape
is open.

Verify the empty-event and missing-event cases through the public consumer
surface. Then use a disposable NIP-29 group that publishes its full roster and
accepts kind `1555`. Add a fresh key and see it before it reports, read a report
through an independent reader, then remove the key and observe the roster
update. Check that losing the roster read marks previously shown data as last
known. Relay authorization and completeness remain relay policy.

The loss of information is established from source and documentation. The relay
scenarios above are verification steps for the resolution. The integrated
infra-monitor roster and its availability behavior are blocked on this gap.
