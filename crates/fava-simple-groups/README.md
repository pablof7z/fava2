# fava-simple-groups

Publish events, read group content and state, manage membership, and discover NIP-29 simple
groups through the people you follow. Compose attributed group lists and content feeds from
saved groups, administrators and members.

`SimpleGroup` holds a group id and the relays chosen for it. The same handle supplies the group
tags and relay selection for its operations. Reads use ordinary subscriptions and live values;
management methods return editable drafts. `List` reads and edits public and encrypted entries
in a kind-10009 saved-groups list.

```rust,ignore
let pizza = SimpleGroup::new("pizza", ["wss://groups.example.com"])?;
pizza.publish(&fava, post).start()?;
```

## Choose a simple group

Supply a nonempty id and one or more relay URL strings. The id is kept as supplied; URL parsing
is delegated to the relay URL parser. The relay collection keeps its supplied order and duplicates.
The handle's relays stay fixed. `id()` and `relays()` expose the selection.

## Groups around the people you follow

`simple_groups_saved_by`, `simple_groups_admined_by` and `simple_groups_membered_by` return
the same native query of `(person, group)` pairs. Their people input accepts a public key,
collection, live value or nested key query. Union combines relationships with **OR** and retains
who supplied each match. The same person/group pair appears once when several paths select it.

This lists groups bookmarked **or** administered by follows of the current public key, then
feeds content from groups bookmarked **or** administered **or** joined by those people:

```rust,ignore
let people = fava.follows(fava.current_pubkey());
let bookmarked = simple_groups_saved_by(&fava, people.clone());
let admined = simple_groups_admined_by(&fava, people.clone(), group_hosts.clone());
let membered = simple_groups_membered_by(&fava, people, group_hosts);

let listed = bookmarked.clone().union(admined.clone());
let list = listed.with_metadata(&fava).start();
for (person, group, metadata) in list.live().snapshot().iter() {
    println!("{person}: {}: {:?}", group.id(), metadata.as_ref().and_then(|m| m.name.as_deref()));
}

let related = bookmarked.union(admined).union(membered);
let feed = Feed::new(related.content_subscriptions(
    &fava,
    |filter| filter.kinds([9, 11]).limit(50),
));
for event in feed.events().snapshot().iter() {
    println!("{}", event.content);
}
```

`with_metadata` keeps every person and group handle, with `None` when matching metadata is unavailable.
Metadata uses the ordinary query's newest `created_at` ordering. `content_subscriptions`
describes one source per distinct selected handle. An unchanged handle keeps its source and
pages; a new handle joins the feed, and a removed handle releases its readers. Overlapping
sources hold each content event once. The relationship query remains available for attribution.
Content comes from any author admitted by your filter: follows selects the groups.

Admin and member relationships search the explicit `group_hosts` supplied by the caller. They
match the people in the hosts' current `p` rows. Member lists may be partial. Saved-group
discovery reads public kind-10009 rows, whose group handles already include their hosts.
Upstream follows and saved-list discovery keep their own routing; content and metadata use the
selected groups' relays. Each source's filter fields and limit are the caller's choices.

The same composition can use these resolved public keys instead of `fava.current_pubkey()`:

| Public identity | Public key |
| --- | --- |
| `_@f7z.io` | `fa984bd7dbb282f07e16e7ae87b26a2a7b9b90b7246a44771f0cf5ae58018f52` |
| `_@fiatjaf.com` | `3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d` |

Recorded public examples from 2026-11-09 include f7z following fiatjaf, who bookmarks,
administers and belongs to `oycleloughr` on `wss://pyramid.fiatjaf.com`; fiatjaf follows Setto,
who has those relationships to **Mix Tape** (`goostublargh`) on `wss://basspistol.org`.
Those two hosts provide a concrete search corpus. The example records overlap all three
relationships; matching any one requested relationship is sufficient.

## Publish an event

Pass a draft (`EventBuilder` or a typed builder wrapper implementing `EventBuilderExt`) with the
kind and content your app chose. `publish` appends the group's `h` row unless that id is already
present, keeps the draft's other fields and rows, and returns the ordinary publication builder
restricted to the handle's relays. Finalized `Event` and `&Event` values are rejected at compile
time so they cannot be re-authored under your keys by mistake; publish an already-signed event
directly with `fava.publish(event).only_on_relays(...)`. Publishing begins at `start()`.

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

`content_subscribe` returns an ordinary subscription builder. Its configuration
closure receives a fresh filter with the handle's group id supplied. You choose the content
kinds, other filter fields and any limit. The subscription asks only the handle's relays.
A limit bounds stored backfill; later matching events continue to arrive.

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

`pizza.metadata(&fava)` returns a lazy `LatestQuery<SimpleGroupMetadata>` (`#[must_use]`): nothing
starts until `.start()`. It supplies the group's metadata-kind and id filter restricted to the
group's relays and tracks the newest event by `(created_at, id)`. The live value from
`.start().live()` is `None` until matching metadata is known. Dropping the started subscription
keeps the read open while any clone of `.live()` is held; dropping the last one releases the read.

```rust,ignore
let mut metadata = pizza.metadata(&fava).start().live();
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
selected relay. Start the query for the relay whose result you want to display. Member rows are
`(relay_pubkey, member_pubkey)`. Administrator rows are `(relay_pubkey, admin)`, where `admin`
contains `pubkey` and `roles`. In both queries, `relay_pubkey` is the group state event's
`pubkey`.

For the first selected relay:

```rust,ignore
let queries = pizza.members(&fava);
let (relay, query) = &queries[0];
let mut members = query.clone().start().live();
loop {
    for (relay_pubkey, member_pubkey) in members.snapshot().iter() {
        println!("{relay} ({relay_pubkey}): {member_pubkey}");
    }
    members.changed().await?;
}
```

Administrator values expose their role labels:

```rust,ignore
let queries = pizza.admins(&fava);
let (_, query) = &queries[0];
let admins = query.clone().start();
for (relay_pubkey, admin) in admins.live().snapshot().iter() {
    println!("{relay_pubkey}: {}: {:?}", admin.pubkey, admin.roles);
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
removes the field. Flags (`private`, `restricted`, `hidden`, `closed`, `livekit`) take a bool;
`private` toggles between `private`/`public` and `closed` toggles between `closed`/`open`.
`supported_kinds(None)` permits every kind; `supported_kinds(Some(vec![]))` permits none.

## Find simple groups on a relay

`simple_groups_on` returns `(relay_pubkey, metadata)`, with the relay pubkey taken from each
metadata event.

```rust,ignore
let found = simple_groups_on(&fava, relay).start();
for (relay_pubkey, metadata) in found.live().snapshot().iter() {
    println!("{relay_pubkey}: {}: {:?}", metadata.id, metadata.name);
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
    println!("public: {} on {:?}", group.id(), group.relays());
}
for group in list.private_groups().unwrap_or_default() {
    println!("private: {} on {:?}", group.id(), group.relays());
}
for relay in list.relays() {
    println!("public relay: {relay}");
}
for relay in list.private_relays().unwrap_or_default() {
    println!("private relay: {relay}");
}

let draft = list.add_private_group(&secret).encrypt(&fava).await?;
```

`groups()` and `relays()` return public rows; `private_groups()` and `private_relays()` return
`Option<Vec<...>>`, returning `None` when encrypted rows are unknown (such as on an undecrypted
event with ciphertext). Private edits use `add_private_group`, `remove_private_group`,
`add_private_relay` and `remove_private_relay`. They require known decrypted rows; encrypt the
edited draft before passing it to the ordinary publisher. Public edits preserve existing encrypted
content.

A `List` is an event draft and takes the ordinary draft setters. Its edits use the supplied
list; choose the newest known version when preparing a publication.
