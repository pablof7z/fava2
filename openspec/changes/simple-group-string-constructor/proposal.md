## Why

Constructing a simple group currently makes callers build a `SimpleGroupId` and parse a `RelayUrl` first. The user wants one call taking the group ID string and relay string, with URL conversion left to its existing owner.

## What Changes

- **BREAKING**: Replace the current constructor with `SimpleGroup::new("group1", "wss://relay2.com/")?`.
- Remove `SimpleGroupId`, `SimpleGroupIdError`, and the caller ceremony they require; use ordinary strings wherever those ID values currently appear.
- Preserve nonempty IDs at construction and exact ID text. Delegate URL parsing and normalization to the existing relay URL parser, without local URL policy or a new error wrapper.
- Update internal readers, builders, saved/reference codecs, example callers and documentation coherently.
- This narrow constructor change does not change `events_in`, implement multi-host groups, or withdraw the settled requirement that one group context can select multiple relays with separate host states.

## Capabilities

### New Capabilities

- `simple-groups-construction`: String-based construction and ownership of ID handling versus relay URL conversion.

### Modified Capabilities

None. Existing OpenSpec capabilities cover group reads and scope helpers but do not specify the constructor.

## Impact

`fava-simple-groups` constructor, ID-bearing fields and their direct codecs/builders; its package tests and README; the simple-groups e2e app. No relay-owner changes or new dependency are needed: the existing `nostr` dependency already owns `RelayUrl::parse` and its error type. The requirement ledger and `docs/specs/protocols.md` record the correction and preserve the wider multi-host requirement.
