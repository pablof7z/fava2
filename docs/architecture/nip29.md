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


## Live lists and fixed operations
`fava-simple-groups` composes live lists and starts fixed-group operations
through `fava.subscribe`:
- `saved_by(&fava, authors)` gives the groups `authors` saved in their kind `10009` lists, as `Live<BTreeSet<SimpleGroup>>`. Malformed `group` rows are ignored.
- `events_in(&fava, groups, filter)` captures an owned group set and gives a `Subscription` to matching events. It adds a fixed `#h` set and asks only the captured hosts. Matching events already cached show at once, wherever they were seen.
- `state_of(&fava, groups)` captures an owned group set and gives the relay-authored state of each captured group, as `Live<Vec<SimpleGroupState>>`.

Follow and saved-list composition remains live. A relay-dependent operation
starts from a snapshot:
```rust
let me = fava.accounts().live().map(|accounts| accounts.current().into_iter().collect());
let follows = fava_follows::follows(&fava, me)?;
let groups = fava_simple_groups::saved_by(&fava, follows)?;
let selected = groups.snapshot().as_ref().clone();
let states = fava_simple_groups::state_of(&fava, selected)?;
```
When the current account switches from Alice to Bob, `groups` becomes the list
for Bob's follows. `states` keeps the captured selection until the app drops it
and starts replacement work from a later snapshot. The operation's results and
each captured host's NIP-11 document remain live.


## Relay-authored state
Kinds `39000` to `39005` count for a group only when both are true:
- the event's `d` tag is the group id;
- the event's author is the `self` key in the host's current NIP-11 document.

`state_of` works in four steps:
1. It derives group ids and hosts once from the owned group set.
2. For each captured host, it reads `fava.relays().relay(host).nip11()` and collects the fixed list of live documents with `all`. That gives each host's current key.
3. It opens one subscription for kinds `39000` to `39005`, with a fixed `#d` set and fixed `on_relays` hosts. It has no author constraint. So the host is asked even before its key is known, its connection exists, and a new connection fetches its document again.
4. A derived value keeps, for each captured group, the live results with `d = id` authored by that host's current key, and folds them into a `SimpleGroupState`.

A group whose host has no usable key, or that has no state yet, is left out. When the host's document changes from key A to key B, the group's state is built from events by B and no longer from events by A. If a later fetch cannot reach the host, its last document and key stay. A host whose first fetch failed has no key until a fetch succeeds. Relay documents are described in [relays](relays.md#nip-11-document).

`on_relays` decides where Fava asks. The group projection does not set
`exclusive_relays`, so a `39000` event authored by the host's key counts even
if another relay sent it.

A `SimpleGroupState` holds the group and the optional current metadata, admins, members, roles, participants and pins. Missing `39002` state does not mean an empty or complete member list. Malformed or unrelated rows are ignored by the decoders and stay in the raw event.


## Publications
A group publication is one ordinary Publication with two explicit contributions.
`apply(&group, builder)` adds the group's `h` tag to an unsigned event builder,
while `fava_simple_groups::scope(groups)` supplies the union of the groups' host
relays as fixed destinations. The app publishes the transformed builder under
that scope.

Applying the same group twice keeps one `h` tag. Supplying several groups to
`scope` addresses every distinct host, though NIP-29 does not promise that a
relay accepts an event with several `h` tags. Each host's answer is recorded for
the exact event id. The fixed group scope bypasses routing. Calling `scope` with
no groups returns an empty scope, and publishing under it is refused with
`PublishError::NoDeliveryPath`.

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
`crates/fava-simple-groups/tests/package.rs` checks that equal group ids at two relays stay two groups with their own state, that later caller collection changes do not retarget existing work, that saved lists remain reactive, that events by a foreign author never become group state, and that a change of the host's key switches whose events count.
