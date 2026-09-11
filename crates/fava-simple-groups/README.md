# fava-simple-groups

NIP-29 simple groups for fava: group values and references, live group lists
and state, management builders, and `apply`, which binds a publication to a
group.

A `SimpleGroup` is a non-empty group id paired with its host relay. Equal ids
at different relays are different groups.

## Live groups and their state

```rust,ignore
use fava_simple_groups::{events_in, saved_by, state_of};

let me = fava.accounts().live().map(|a| a.current().into_iter().collect());
let follows = fava_follows::follows(&fava, me)?;
let groups = saved_by(&fava, follows)?;         // Live<BTreeSet<SimpleGroup>>
let states = state_of(&fava, groups.clone())?;  // Live<Vec<SimpleGroupState>>
let notes = events_in(&fava, groups, Filter::new().kind(Kind::TextNote))?;
```

When the current account switches from Alice to Bob, `states` becomes the state
of the groups Bob's follows saved.

`state_of` counts kinds 39000 to 39005 only when the event's `d` tag is the
group id and its author is the `self` key in the host's current NIP-11
document. It asks only the hosts. A group whose host has no usable key, or
that has no state yet, is left out. `events_in` asks each host besides the
routed relays and shows matching cached events from anywhere.

## Encode a shareable group address

```rust,ignore
use fava_simple_groups::{GroupId, GroupReference, SimpleGroup};

let group = SimpleGroup::new(GroupId::new("photos")?, "wss://groups.example".parse()?);
let reference = GroupReference {
    group: group.clone(),
    relay_key: host_key,
    invite_code: Some("welcome-2026".into()),
};
let encoded = reference.encode()?;
assert_eq!(GroupReference::decode(&encoded)?.group, group);
```

The relay key in an address is a hint. The host's NIP-11 document gives the
current key.

## Publish to a group

```rust,ignore
use fava_publications::PublicationInput;
use fava_simple_groups::{apply, edit_metadata, MetadataEdit};

let builder = edit_metadata(&group, MetadataEdit {
    name: Some("Photography".into()),
    restricted: true,
    ..Default::default()
});
let input = apply(&group, PublicationInput::from(builder))?;
fava.publish(input)?;
```

`apply` adds the group's `h` tag and adds the host to the input's explicit
destinations, so routing is bypassed. Applying the same group again keeps one
tag and one destination. It refuses a signed event.

This crate keeps no state of its own. It opens subscriptions through `fava`
like any app. See [NIP-29](../../docs/architecture/nip29.md).
