## Why

Constructing a simple group currently makes callers build a `SimpleGroupId` and parse a `RelayUrl` first. The user wants one ID string and always a relay-string collection, including for a single relay, with URL conversion left to its existing owner.

## What Changes

- **BREAKING**: Replace the current constructor with `SimpleGroup::new("group1", ["wss://relay2.com/"])?`; several relay strings use the same constructor.
- Remove `SimpleGroupId`, `SimpleGroupIdError`, and the caller ceremony they require; use ordinary strings wherever those ID values currently appear.
- Represent one ID across its selected fixed relay collection. Preserve nonempty IDs and at least one relay at construction. Delegate each URL unchanged to the existing parser without local URL policy or a new error wrapper; retain distinct selected hosts in first-occurrence order as already requested.
- Update internal readers, builders, saved/reference codecs, example callers and documentation coherently.
- Reconcile direct consumers of the relay collection: group reads use all selected hosts, state stays separate per host, publication scope includes all selected hosts, and references preserve the host collection.
- Cross-group filter pairing, live relay mutation, new saved-row wire encodings and automatic merging of unrelated saved entries stay outside this change.

## Capabilities

### New Capabilities

- `simple-groups-construction`: String ID and fixed relay-string collection, with coherent state, scope and reference use.

### Modified Capabilities

None. Existing OpenSpec capabilities cover group reads and scope helpers but do not specify the constructor.

## Impact

`fava-simple-groups` value, constructor, ID-bearing fields, host iteration, state results, scope and reference codecs; its package tests and README; the simple-groups e2e app. No relay-owner changes or new dependency are needed: `nostr` already owns `RelayUrl::parse` and its error type. The requirement ledger and product specs record the correction.
