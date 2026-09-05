# NIP-29 simple groups
Fava can read, publish and manage relay-hosted groups through ordinary queries and publications while each group remains bound to one authoritative relay.


## Group identity
A simple group is exactly one group id paired with one host relay:
```rust
// Illustrative only.
pub struct SimpleGroup {
    pub id: GroupId,
    pub relay: RelayUrl,
}
```
The same id at another relay is another group. Migration, replication and forking are collections or transitions between these identities; Fava does not merge their state or histories.
A group reference codec reads and writes the NIP-29 `naddr`, including the relay public key, group id, relay hint and optional invite code. Decoding a reference does not make its relay key current truth; the host's current NIP-11 document does.


## Relay-authored state
Kinds `39000` through `39005` are authoritative only when all of these are true:
- the event has the group's `d` value;
- Events records an occurrence at that group's host relay;
- the event author equals the usable `self` public key in that relay's current NIP-11 document.
Relays owns each relay's NIP-11 document because it already owns the stable Relay identified by that URL. There is no second relay-document owner. The document is accepted as external material; fields a reader does not understand remain untouched. An absent or malformed `self` field yields no relay public key rather than invalidating the document. NIP-29 consumes the current `RelayDocumentState` defined by [Relays](relays.md); it does not repeat or own that state machine.
A successful load replaces the current document atomically. A failed refresh retains the previous document and records the failure; failure is not a claim that its fields became false. A successful document without a usable `self` key removes the prior key.
The first current query that requires a relay author loads the document. A replacement physical Connection loads it again. An app may explicitly request another load through the Relay handle. There is no periodic refresh or cache-expiry poll. NIP-11 has no push signal, so a server-side key change cannot become known until one of those honest triggers causes another load.
Subscriptions' closed query plan supports one inspectable relay-author predicate: qualify a bound event only when its author equals the current NIP-11 public key of the relay field in the same complete binding value. This operation creates relay-document demand and a dependency on Relay state; it is not a protocol callback. The event selection still acquires kinds `39000`–`39005` from the host with `OnlyFrom(host)`, so raw matching events remain available even while the key is unknown. The typed projection receives only qualified bound matches.
Each affected `SubscriptionSource` exposes the current relay-author qualification beside its per-relay source state. With no usable key, raw matches remain in `SubscriptionState.matches` but authoritative typed group state is empty. When the key changes, Subscriptions rereads the Relay level, retracts old-author contributions and admits stored events by the new author in one Subscription transition.


## Queries
`fava-simple-groups` constructs inert query values:
- `events_in(groups, query)` binds each complete `(group id, relay)` value, adds its `h` predicate and uses `From(host)`;
- `state_of(groups)` binds `d=id`, uses `OnlyFrom(host)`, applies relay-author qualification and projects current kinds `39000`–`39005`;
- `saved_by(authors)` reads current kind `10009` winners and tolerantly extracts one correlated group per usable `group` row;
- group discovery queries retain the host paired with every discovered id.
Group content uses `From(host)`, not `OnlyFrom(host)`. The host determines acquisition, while any matching accepted local event may appear immediately. Relay-authored state uses `OnlyFrom(host)` because an occurrence at that host is part of its meaning.
A `SimpleGroupState` keeps one exact group and the optional current metadata, admins, members, roles, LiveKit participants and pins for that group. Missing `39002` state does not prove an empty or complete member list. Malformed or unrelated rows are ignored by typed decoders and remain present in the raw event.
One final reactive query may derive followed authors, their kind `10009` winners, correlated groups and each group's relay-scoped state. The app opens no intermediate Subscription and never reconstructs `(group id, relay)` pairs from separate sets.


## Publications
A group publication is one ordinary Publication. Applying a group to its input does both things that make the intention complete:
- adds the group's `h` row to the authored event body;
- unions the host into that input's exact publication destinations.
Repeated group application keeps one event body and one exact destination set. It may therefore address several groups, although NIP-29 does not promise that every relay accepts an event carrying several `h` rows. Each host's `OK` or refusal remains a fact for that exact event id.
The group operation and `Fava::to` write the same generic publication-destination value. There is no hidden group relay list, protocol publish operation or second delivery path. Exact group destinations bypass Routing.
Management constructors return authorless ordinary event builders for current NIP-29 kinds:
```text
9000 put-user          9001 remove-user
9002 edit-metadata     9005 delete-event
9007 create-group      9008 delete-group
9009 create-invite     9010 update-pin-list
9021 join-request      9022 leave-request
```
`put-user` preserves the roles supplied for each individual user. `update-pin-list` replaces the complete ordered list. Parent and child changes use complete `9002` metadata; there is no separate subgroup-creation kind. Accounts selects the author, Publications owns local-first acceptance and signing, Events accepts the signed candidate, and Relays owns delivery.


## Saved groups
Kind `10009` reading and tolerant decoding are supported. Durable mutation is not part of the MVP.
A future saved-group update is a pure one-shot constructor: it receives the app-selected current `EventRecord`, preserves public and encrypted private rows, unknown material, ordering and unrelated duplicates, applies the requested protocol change, and returns one complete `EventBuilder`. Publications persists that builder without interpreting kind `10009` or revisiting it after acceptance. An operation that must alter encrypted private rows additionally needs explicit decryption and encryption input; the initial boundary does not invent it. Core does not become a generic tag or encrypted-JSON editor.


## Package boundary
`fava-simple-groups` owns only immutable protocol vocabulary: group values, reference codecs, tolerant decoders, query constructors, typed projections and event builders. It owns no subscription, mutable group state, relay document, connection, signer, publication, persistence, timer or runtime registration.
Fava does not infer negative membership from optional state, choose migration or fork policy, merge groups across relays, choose `previous` references, or own LiveKit HTTP/JWT work. Those are protocol omissions or app decisions, not hidden group machinery.


## Executable proof
One unchanged Subscription must react through this chain:
```text
current account changes
→ followed authors change
→ their current kind 10009 winners change
→ exact (group id, relay) values change
→ host-bound group state demand changes
→ typed current group states and sources change
```
The proof also establishes that cached group content appears locally through `From(host)`, foreign authors cannot produce authoritative `39000`–`39005` state, a late relay document can activate an already stored matching event, a changed relay key retracts the old author, equal group ids at two relays remain separate, group publications bypass Routing, and no protocol package owns a lifecycle.
