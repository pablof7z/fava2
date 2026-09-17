# NIP-29 simple groups
Fava reads, publishes and manages relay-hosted groups through ordinary subscriptions and publications. Each group is bound to one host relay.


## Group identity
A simple group is one group id paired with one host relay:
```rust
pub struct SimpleGroup {
    pub id: GroupId,
    pub relay: RelayUrl,
}
```
The same id at another relay is another group. Fava does not merge the state or history of groups across relays.
`GroupReference` reads and writes the NIP-29 `naddr`, with the relay public key, group id, relay hint and optional invite code. The relay key in a reference is only a hint. The host's current NIP-11 document says which key is current.


## Live values
`fava-simple-groups` builds live values from `fava.subscribe`:
- `saved_by(&fava, authors)` gives the groups `authors` saved in their kind `10009` lists, as `Live<BTreeSet<SimpleGroup>>`. Malformed `group` rows are ignored.
- `events_in(&fava, groups, filter)` gives a `Subscription` to events in `groups` that match `filter`. It adds a live `#h` from the group ids and asks each group's host besides the routed relays. Matching events already cached show at once, wherever they were seen.
- `state_of(&fava, groups)` gives the relay-authored state of each group, as `Live<Vec<SimpleGroupState>>`.

These compose like any live value. An app that shows the groups saved by the people the current account follows writes:
```rust
let me = fava.accounts().live().map(|accounts| accounts.current().into_iter().collect());
let follows = fava_follows::follows(&fava, me)?;
let groups = fava_simple_groups::saved_by(&fava, follows)?;
let states = fava_simple_groups::state_of(&fava, groups)?;
```
When the current account switches from Alice to Bob, `states` becomes the state for Bob's follows. No app code reacts to the switch.


## Relay-authored state
Kinds `39000` to `39005` count for a group only when both are true:
- the event's `d` tag is the group id;
- the event's author is the `self` key in the host's current NIP-11 document.

`state_of` works in three steps:
1. For each host, it reads `fava.relays().relay(host).nip11()` and collects the documents with `all`. That gives each host's key.
2. It opens one subscription for kinds `39000` to `39005`, with a live `#d` from the group ids and a scoped `on_relays` snapshot of the hosts. It has no author constraint. So the host is asked even before its key is known, its connection exists, and a new connection fetches its document again.
3. A derived value keeps, for each group, the events with `d = id` authored by that host's current key, and folds them into a `SimpleGroupState`.

A group whose host has no usable key, or that has no state yet, is left out. When the host's document changes from key A to key B, the group's state is built from events by B and no longer from events by A. If a later fetch cannot reach the host, its last document and key stay. A host whose first fetch failed has no key until a fetch succeeds. Relay documents are described in [relays](relays.md#nip-11-document).

`on_relays` decides where Fava asks. The group projection does not set
`exclusive_relays`, so a `39000` event authored by the host's key counts even
if another relay sent it.

A `SimpleGroupState` holds the group and the optional current metadata, admins, members, roles, participants and pins. Missing `39002` state does not mean an empty or complete member list. Malformed or unrelated rows are ignored by the decoders and stay in the raw event.


## Publications
A group publication is one ordinary Publication. `apply(&group, input)` does both things that bind it to the group:
- it adds the group's `h` tag to the event;
- it adds the host to the input's explicit destinations.

Applying the same group twice keeps one `h` tag and one destination. Applying several groups addresses several hosts, though NIP-29 does not promise that a relay accepts an event with several `h` tags. Each host's answer is recorded for the exact event id. `apply` refuses a signed event. Explicit destinations bypass routing.

Management builders return authorless event builders for the NIP-29 kinds:
```text
9000 put-user          9001 remove-user
9002 edit-metadata     9005 delete-event
9007 create-group      9008 delete-group
9009 create-invite     9010 update-pin-list
9021 join-request      9022 leave-request
```
`put-user` keeps the roles given for each user. `update-pin-list` replaces the whole ordered list. Parent and child changes use complete `9002` metadata. Accounts selects the author and signs, Publications stores and sends, and Events accepts the signed event.


## Saved groups
Reading and decoding kind `10009` is supported. Changing a saved-group list is not part of the MVP.
A future update would be a pure builder: it takes the current event, keeps public and encrypted rows, unknown material, ordering and unrelated duplicates, applies the change, and returns one complete `EventBuilder`. Changing encrypted rows would also need explicit decryption and encryption input.


## Package boundary
`fava-simple-groups` holds no state of its own. It has group values, reference codecs, decoders, event builders, and the three functions above, which open subscriptions through `fava` like any app. It holds no relay document, connection, signer or persisted state.
Fava does not infer that someone is not a member from missing state, choose a replication or fork policy, merge groups across relays, choose `previous` references, or do LiveKit HTTP or JWT work.


## Tests
`crates/fava-simple-groups/tests/package.rs` checks that equal group ids at two relays stay two groups with their own state, that events by a foreign author never become group state, and that a change of the host's key switches whose events count.
