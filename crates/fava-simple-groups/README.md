# fava-simple-groups

Publish any event into NIP-29 simple groups, read members and administrators, manage groups, and edit saved-group lists.

A simple group is a string id and a fixed collection of relays. `publish` adds the group's `h`
tag and targets its relays, returning the ordinary publication builder. Management methods build
NIP-29 drafts. Reads return ordinary subscription builders or typed live values; `List` edits
the public and encrypted rows of a kind-10009 saved-groups list.

```rust,ignore
let pizza = SimpleGroup::new("pizza", ["wss://groups.example.com"])?;
let post = EventBuilder::new().kind(9).set_content("hello");
pizza.publish(&fava, post).start()?;
```

## Publish into simple groups

The id is nonempty and kept as supplied. Relay strings are parsed by the relay URL parser;
supply at least one. The collection keeps the order and duplicates supplied.

`SimpleGroupPublish::publish` works on a group, an array, a slice or a vector of group references.
It appends each absent `h` row once and preserves every existing draft field and row. A
collection sends one event with all its selected group ids to the union of their relays.

```rust,ignore
[&pizza, &pasta]
    .publish(&fava, EventBuilder::new().kind(1).set_content("hello both rooms"))
    .start()?;

pizza.publish(&fava, draft).with_session(other_signer).start()?;
```

Publishing starts when `start` is called. The logged-in session signs by default; the returned
publication builder supplies ordinary session and delivery settings and publication progress.

## Manage a simple group

Each method returns a draft with the group's `h` row. Publish it through the same operation.
Set an optional reason with the draft's ordinary `set_content` method. The relay decides which
actions the publishing session may perform.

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
| `edit_metadata(current)` | Edit metadata from a relay's selected version |
| `delete_event(id)` | Delete an event |
| `create_group()` | Request group creation |
| `delete_group()` | Delete the group |
| `create_invite(code)` | Create an invite code |
| `update_pin_list(pins)` | Replace the entire ordered pin list |
| `join_request(code)` | Request admission, optionally with a code |
| `leave_request()` | Request departure |

Pins are `SimpleGroupPin` values converted from an event id or an addressable-event coordinate.
Their order is their display order; an empty list clears the pins.

```rust,ignore
let pins = [event_id.into(), address.into()];
pizza.publish(&fava, pizza.update_pin_list(pins)).start()?;
```

## Read a group's events

`events_in` partitions the selected groups by relay. Its closure receives a fresh group filter
for each relay and adds the desired kinds, limits and other fields. Each returned subscription
builder asks only that relay, for only the ids selected on it: `red` on relay 1 and `blue` on
relay 2 stay separate. The relay set is fixed when the descriptions are constructed.

```rust,ignore
let feeds: Vec<_> = events_in(&fava, [&pizza, &pasta], |filter| filter.kinds(9).limit(50))
    .into_iter()
    .map(|(relay, read)| read.on_change(move |change| {
        for event in &change.added_or_updated {
            println!("{relay}: {}: {}", event.pubkey, event.content);
        }
    }).start())
    .collect();
```

A published event joins its group's read after a selected relay accepts or returns it.
`simple_group_filter(ids)` supplies the `h` field for other query compositions; its ids can be
explicit, live or supplied by a nested query.

## Read members and administrators

`group.members(&fava)` and `group.admins(&fava)` return a query for each selected relay, paired
with that relay's URL. Each value retains the state event's signing key alongside a member key
or a `SimpleGroupAdmin` (`pubkey`, `roles`). State is read from the selected relay directly.

```rust,ignore
let members: Vec<_> = pizza.members(&fava).into_iter()
    .map(|(relay, query)| (relay, query.start()))
    .collect();
for (relay, read) in &members {
    for (signer, member) in read.live().snapshot().iter() {
        println!("{relay}, signed by {signer}: {member}");
    }
}
```

The live value follows state updates. An absent member event and a published empty list both
give an empty set. The relay may publish a partial member list, so the set is what it disclosed.

## Find simple groups on a relay

`simple_groups_on` reads the metadata a selected relay returns, paired with the signing key.

```rust,ignore
let found = simple_groups_on(&fava, relay).start();
for (signer, metadata) in found.live().snapshot().iter() {
    println!("{signer}: {}: {:?}", metadata.id, metadata.name);
}
```

## Read current metadata

`group.metadata(&fava)` starts the read immediately and returns `Live<Option<SimpleGroupMetadata>>`.
It asks the selected relays for the group's metadata and follows the newest event by `created_at`.
The value is `None` until metadata is known. Keep the live value, or a clone, for as long as the
read is needed; dropping the last one releases it.

```rust,ignore
let mut metadata = pizza.metadata(&fava);
loop {
    if let Some(current) = metadata.snapshot().as_ref() {
        println!("{:?}", current.name);
    }
    metadata.changed().await?;
}
```

## Edit metadata

`SimpleGroupMetadata::from_event` decodes a selected kind-39000 event. Its typed fields expose
the name, picture, banner, description, access flags, supported kinds, parent and ordered children;
`tags` retains every original row. Unreadable optional values are skipped.

`edit_metadata(Some(&current))` carries the original rows into a kind-9002 draft, replacing the
`d` rows with the selected group's `h` row. Each setter changes only its own rows. An edit
keeps ordered children and unknown rows. `edit_metadata(None)` starts a fresh metadata edit.
Choose the single relay whose metadata version is being edited.

```rust,ignore
let on_relay = SimpleGroup::new(pizza.id(), [relay.as_str()])?;
let current = SimpleGroupMetadata::from_event(&metadata_event);
let edit = on_relay.edit_metadata(current.as_ref())
    .name(Some("Pizza Lovers".into()))
    .closed(true);
on_relay.publish(&fava, edit).start()?;
```

Text setters (`name`, `picture`, `banner`, `about`, `parent`) take `Option<String>`; `None`
removes that field. Flags (`private`, `restricted`, `hidden`, `closed`, `livekit`) take a bool.
`supported_kinds(None)` permits every kind; `supported_kinds(Some(vec![]))` permits none.

## Read saved simple groups

`simple_group_list(authors)` selects kind-10009 lists. `saved_simple_groups(&event)` reads their
public group rows, returning `(saver, group)` pairs. Each row retains its own relay; unreadable
rows are skipped. `simple_groups_saved_by(&fava, authors)` returns those pairs as a live query.
Its authors can be a key, a collection, a live set or a nested query of keys.

```rust,ignore
let saved = simple_groups_saved_by(&fava, followed_keys).start();
for (saver, group) in saved.live().snapshot().iter() {
    println!("{saver} saved {} on {:?}", group.id(), group.relays());
}
```

## Edit the saved-groups list

`List::new()` starts a kind-10009 list. `List::from(&event)` preserves its content and rows for
public edits; `List::from(&decrypted)` also makes its encrypted rows available. Every ordinary
draft setter works on a list, and it converts to an event builder for ordinary publication.

```rust,ignore
let list = List::from(&latest_list)
    .add_group(&pizza)
    .add_relay(&relay)
    .remove_group(&old_group);
fava.publish(list).start()?;
```

An add keeps an already matching row as it is. A remove deletes every match, including group
rows carrying a display name. Other rows and their order survive. `add_group` and `remove_group`
operate on one row per relay selected by the group. Relay-browser rows use `add_relay` and
`remove_relay`.

Use the corresponding `add_private_group`, `remove_private_group`, `add_private_relay` and
`remove_private_relay` methods for encrypted rows. A private edit needs known decrypted rows;
encrypt the edited draft before publishing it.

```rust,ignore
let list = List::from(&decrypted_list)
    .add_private_group(&secret)
    .encrypt(&fava)
    .await?;
fava.publish(list).start()?;
```

`groups()` and `relays()` read the public rows and any known decrypted rows. Edits apply to the
supplied list; build them from the newest known version when publishing.
