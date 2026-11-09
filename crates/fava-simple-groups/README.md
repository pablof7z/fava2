# fava-simple-groups

Publish events, read group content and state, manage membership, and edit saved-group lists through
NIP-29 simple-group handles.

`SimpleGroup` holds a group id and the relays chosen for it. The same handle supplies the group
tags and relay selection for its operations. Reads use ordinary subscriptions and live values;
management methods return editable drafts. `List` reads and edits public and encrypted entries
in a kind-10009 saved-groups list.

**Proposal status:** `content_subscribe` below is the proposed content-read method and is not
implemented yet. The other operations shown are implemented.

```rust,ignore
let pizza = SimpleGroup::new("pizza", ["wss://groups.example.com"])?;
pizza.publish(&fava, post).start()?;
```

## Choose a simple group

Supply a nonempty id and one or more relay URL strings. The id is kept as supplied; URL parsing
is delegated to the relay URL parser. The relay collection keeps its supplied order and duplicates.
The handle's relays stay fixed. `id()` and `relays()` expose the selection.

## Publish an event

Pass a draft with the kind and content your app chose. `publish` appends the group's `h` row
unless that id is already present, keeps the draft's other fields and rows, and returns the
ordinary publication builder restricted to the handle's relays. Publishing begins at `start()`.

```rust,ignore
pizza.publish(&fava, post).start()?;
pizza.publish(&fava, another_post).with_session(other_signer).start()?;
```

The logged-in session signs by default. The returned builder accepts ordinary session and
delivery settings; `start()` returns the publication identifier. Progress and relay answers
belong to the resulting publication.

An event can belong to several simple groups. The same operation on an array, slice or vector
of group references adds each selected id and publishes to their relay union:

```rust,ignore
[&pizza, &pasta].publish(&fava, post).start()?;
```

## Read group content

The proposed `content_subscribe` returns an ordinary subscription builder. Its configuration
closure receives a fresh filter with the handle's group id supplied. You choose the content
kinds, other filter fields and any limit. The subscription asks only the handle's relays.

```rust,ignore
let messages = pizza
    .content_subscribe(&fava, |filter| filter.kinds(9).limit(50))
    .on_change(|change| {
        for event in &change.added_or_updated {
            println!("{}: {}", event.pubkey, event.content);
        }
        for id in &change.removed {
            println!("removed {id}");
        }
    })
    .start();
```

The builder accepts ordinary subscription settings and callbacks. An event published through
the handle joins its matching content read while publishing to a selected relay is pending,
and remains eligible once a selected relay accepts or returns it.

## Read current metadata

`pizza.metadata(&fava)` starts a read immediately and returns `Live<Option<SimpleGroupMetadata>>`.
It supplies the group's metadata-kind and id filter and uses the ordinary query's newest
`created_at` ordering. The value is `None` until matching metadata is known. Keep the live value
or a clone while it is needed; dropping the last one releases the read.

```rust,ignore
let mut metadata = pizza.metadata(&fava);
loop {
    if let Some(current) = metadata.snapshot().as_ref() {
        println!("{:?}", current.name);
    }
    metadata.changed().await?;
}
```

Metadata exposes the name, picture, banner, description, access flags, supported kinds, parent
and ordered children. Its `tags` retains every original row. `SimpleGroupMetadata::from_event`
decodes a metadata event selected by your app; unreadable optional values are skipped.

## Read members and administrators

`pizza.members(&fava)` and `pizza.admins(&fava)` return `(relay, query)` pairs, one for each
selected relay. Start the query for the relay whose result you want to display. Each value pairs
the state event's signing key with a member key or a `SimpleGroupAdmin` containing `pubkey` and
`roles`.

For the first selected relay:

```rust,ignore
let queries = pizza.members(&fava);
let (relay, query) = &queries[0];
let mut members = query.clone().start().live();
loop {
    for (signer, member) in members.snapshot().iter() {
        println!("{relay}, signed by {signer}: {member}");
    }
    members.changed().await?;
}
```

Administrator values expose their role labels:

```rust,ignore
let queries = pizza.admins(&fava);
let (_, query) = &queries[0];
let admins = query.clone().start();
for (signer, admin) in admins.live().snapshot().iter() {
    println!("{signer}: {}: {:?}", admin.pubkey, admin.roles);
}
```

The values follow state updates. An absent member event and an empty member list both give an
empty set. A relay may disclose only part of its member list.

## Manage a simple group

Each method returns a draft with the handle's `h` row. Publish it through that same handle.
An optional reason uses the draft's ordinary content setter. The relay decides which actions
the publishing session may perform.

```rust,ignore
pizza.publish(&fava, pizza.create_group()).start()?;
pizza.publish(&fava, pizza.put_user(bob, ["moderator"])).start()?;
pizza.publish(&fava, pizza.remove_user(bob).set_content("spam")).start()?;
pizza.publish(&fava, pizza.join_request(Some("welcome"))).start()?;
```

| Method | Action |
| --- | --- |
| `put_user(user, roles)` | Add a member or replace their roles |
| `remove_user(user)` | Remove a member |
| `edit_metadata(current)` | Edit the supplied metadata |
| `delete_event(id)` | Delete an event |
| `create_group()` | Request group creation |
| `delete_group()` | Delete the group |
| `create_invite(code)` | Create an invite code |
| `update_pin_list(pins)` | Replace the entire ordered pin list |
| `join_request(code)` | Request admission, optionally with a code |
| `leave_request()` | Request departure |

Pins are `SimpleGroupPin` values converted from an event id or addressable-event coordinate.
Their order is their display order; an empty list clears the pins.

```rust,ignore
let pins = [event_id.into(), address.into()];
pizza.publish(&fava, pizza.update_pin_list(pins)).start()?;
```

### Edit metadata

`edit_metadata(Some(&current))` keeps the supplied metadata's rows, replacing `d` with the
handle's `h` row. Each setter changes only its own fields, preserving unknown rows and child
order. `edit_metadata(None)` starts a fresh edit.

```rust,ignore
let current = SimpleGroupMetadata::from_event(&metadata_event);
let edit = pizza.edit_metadata(current.as_ref())
    .name(Some("Pizza Lovers".into()))
    .closed(true);
pizza.publish(&fava, edit).start()?;
```

Text setters (`name`, `picture`, `banner`, `about`, `parent`) take `Option<String>`; `None`
removes the field. Flags (`private`, `restricted`, `hidden`, `closed`, `livekit`) take a bool.
`supported_kinds(None)` permits every kind; `supported_kinds(Some(vec![]))` permits none.

## Find simple groups

`simple_groups_on` returns the metadata a selected relay provides, paired with the signing key:

```rust,ignore
let found = simple_groups_on(&fava, relay).start();
for (signer, metadata) in found.live().snapshot().iter() {
    println!("{signer}: {}: {:?}", metadata.id, metadata.name);
}
```

`simple_groups_saved_by` reads public kind-10009 group rows and retains who saved each one.
Its authors can be a key, a collection, a live set or a nested query of keys. Each readable row
keeps its own group id and relay; unreadable rows are skipped.

```rust,ignore
let saved = simple_groups_saved_by(&fava, followed_keys).start();
for (saver, group) in saved.live().snapshot().iter() {
    println!("{saver} saved {} on {:?}", group.id(), group.relays());
}
```

`simple_group_list(authors)` supplies the saved-list filter for your own query compositions;
`saved_simple_groups(&event)` returns the same `(saver, group)` pairs from a list event.

## Read and edit saved lists

`List::new()` starts a kind-10009 list. `List::from(&event)` keeps an existing event's content
and rows for public edits. Add and remove groups or relay-browser entries:

```rust,ignore
let list = List::from(&latest_list)
    .add_group(&pizza)
    .add_relay(&relay)
    .remove_group(&old_group);
for group in list.groups() {
    println!("{} on {:?}", group.id(), group.relays());
}
```

An add preserves an already matching row. A remove deletes every match, including a group row
with a display name. Other rows, content and order survive. Group edits operate on one row per
relay selected by the handle. Relay-browser entries use `add_relay` and `remove_relay`.

For public and encrypted entries together, supply an already decrypted event:

```rust,ignore
let list = List::from(&decrypted_list);
for group in list.groups() {
    println!("{} on {:?}", group.id(), group.relays());
}
for relay in list.relays() {
    println!("{relay}");
}

let draft = list.add_private_group(&secret).encrypt(&fava).await?;
```

Private edits use `add_private_group`, `remove_private_group`, `add_private_relay` and
`remove_private_relay`. They require known decrypted rows; encrypt the edited draft before
passing it to the ordinary publisher. Public edits preserve existing encrypted content.

A `List` is an event draft and takes the ordinary draft setters. Its edits use the supplied
list; choose the newest known version when preparing a publication.
