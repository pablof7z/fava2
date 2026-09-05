# Simple groups: read, post and manage

A group app uses typed NIP-29 values and one ordinary Fava lifecycle. The app never writes protocol kind numbers or raw `h`, `d`, `group` or relay-host tags.

```rust
// Illustrative only.
let group_a = SimpleGroup::new("group1", relay1);
let group_b = SimpleGroup::new("group2", relay2);

let chat = fava.subscribe(simple_groups::events_in(
    [group_a.clone()],
    Query::events().kinds([9]),
));
let state = fava.subscribe(simple_groups::state_of([group_a.clone()]));

fava.publish(
    EventBuilder::note("hello")
        .simple_group(&group_a)
        .simple_group(&group_b),
).await?;

fava.publish(simple_groups::create_invite(&group_a, "invite-code")).await?;
fava.publish(simple_groups::put_users(
    &group_a,
    [GroupUser::new(bob, ["member"])],
)).await?;

let saved = fava.subscribe(simple_groups::saved_by(CurrentAccount::key()));
```

Each group identity is the exact `(group id, relay)` pair. Its state selection uses `OnlyFrom` for that relay and qualifies kinds `39000`–`39005` against the relay's current NIP-11 `self` key. Another relay or author using the same id cannot supply authoritative state. Foreign-author events remain available as raw matches. The group value binds the `d` filter, source and relay-author predicate through structural `ValueField` tokens; no callback, Cartesian relay set or source-entry parsing reconstructs the association.

Adding two groups to one event remains one `EventBuilder`. Each addition contributes its group tag and explicit publication relay. Those relays do not merge with app, outbox, hint or fallback routers. Group management builders likewise carry the host relay required by their exact group.

The executable fixture must prove:

1. opening returns cached chat and state synchronously;
2. relay updates change the same Subscription handles;
3. a foreign author cannot supply typed relay state, and loading or changing NIP-11 `self` reevaluates stored events;
4. equal group ids at different relays remain separate;
5. one event is published to both group relays without a second publish path;
6. a newer accepted kind `10009` winner updates the same saved-groups Subscription;
7. no Router runs for the explicit group selections or publications;
8. dropping the last Subscription releases its demand without polling.

The design fails if the app coordinates child subscriptions, supplies raw protocol tags, or lets one relay's group state satisfy another relay's group. Durable saved-group updates remain outside this MVP; a later update must take the app-selected current `EventRecord` and return one complete builder without hidden rebasing.
