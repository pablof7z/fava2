# fava-simple-groups

`fava-simple-groups` provides pure NIP-29 simple-group vocabulary for Fava:
group identities and references, NIP-29 queries and decoded state projections,
management event builders, and the one composable operation that applies a
group to ordinary publication input.

## Responsibilities and owned state

This crate has no runtime owner or mutable service state. `SimpleGroup` is a
complete `(non-empty id, host relay)` value, so equal ids at different relays
remain distinct. Its query plans preserve the generic Subscriptions lifecycle;
its builders preserve the generic Accounts, Publications, and Relays
lifecycle.

## Encode a shareable group address

```rust,ignore
use fava_events::RelayUrl;
use fava_simple_groups::{GroupId, GroupReference, SimpleGroup};
use nostr::prelude::Keys;

let group = SimpleGroup::new(
    GroupId::new("photos").expect("group ids are non-empty"),
    RelayUrl::parse("wss://groups.example")?,
);
let reference = GroupReference {
    group: group.clone(),
    relay_key: Keys::generate().public_key(),
    invite_code: Some("welcome-2026".into()),
};

let encoded = reference.encode().expect("reference fields are valid");
assert_eq!(
    GroupReference::decode(&encoded)
        .expect("encoded reference decodes")
        .group,
    group,
);
```

The relay in this address is a hint. Relay-owned NIP-11 state, not this value,
supplies the host's current identity key.

## Build and route a group-management event

```rust,ignore
use fava_publications::PublicationInput;
use fava_simple_groups::{apply, edit_metadata, MetadataEdit};

let builder = edit_metadata(
    &group,
    MetadataEdit {
        name: Some("Photography".into()),
        restricted: true,
        ..Default::default()
    },
);
let input = apply(&group, PublicationInput::from(builder))
    .expect("a builder can carry group context");

// `input` has one h tag for the group and an explicit destination at group.relay.
```

Pass the resulting input to Publications (or `Fava::publish`) for account
selection, signing, durable intent, and delivery. Calling `apply` again for the
same group leaves the group tag singular and keeps the destination set
normalized.

## Boundary

This crate does not retain group records, verify relay authority, sign events,
store publication state, or operate connections. It supplies only NIP-29
meaning over the generic owners.
