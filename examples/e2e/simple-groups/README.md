# Simple groups: read, post into several at once, manage, save

A group-chat app watches one group's messages and its relay-authored state, writes a single event
that exists in two groups at once, runs the NIP-29 lifecycle without ever typing a kind number, and
keeps the user's own saved-group list (kind 10009) up to date. Nothing in the app names a relay for
group work: the group carries its relays, the builder carries the route, and `fava` is the only
door out.

## The API

```rust
let fava = Fava::builder().with_simple_groups().build()?;

let group_a = SimpleGroup::new("group1", ["wss://relay1"])?;
let group_b = SimpleGroup::new("group2", ["wss://relay2"])?;

// content and state are two queries on the same group
fava.observe(group_a.events(Query::events().kinds([Kind::from(9_u16)])?)?)?;
fava.observe(group_a.meta_events([SimpleGroupStateEventKind::Metadata])?)?;
group_a.relays();

// one event, two groups: each .simple_group() adds the h tag and appends the group's relays
fava.publish(
    EventBuilder::new(Kind::from(9_u16))
        .content("hello")
        .simple_group(&group_a)?
        .simple_group(&group_b)?,
)?;

// lifecycle constructors: no kind numbers, no raw tags, no author argument
fava.to(group_a.relays())?.publish(fava_simple_groups::invite(&group_a, bob)?)?;
// create_group · edit_metadata · invite · join_request · put_user · remove_user
// leave_group · delete_group · delete_event · create_subgroup

// the user's kind-10009 list: one query for both saved groups and saved relays
fava.observe(saved_group_lists([me]))?;
fava.publish(fava_simple_groups::save_simple_group(&group_a)?)?;
// rename_saved_simple_group · remove_saved_simple_group · save_relay · remove_saved_relay

// reverse discovery off kinds 39001/39002
fava.observe(simple_groups_where_admin([me])?)?;
fava.observe(simple_groups_where_member([me])?)?;
```

## Why it looks like this

Multi-group is the founding requirement. Told one event could only live in one group, he answered
(25732): "that's a broken design then -- an event should be able to exist in multiple groups -- how
could the dsl/api/architecture support that?" He then wrote the shape himself (25829-25843):
".simple_group(group1) .simple_group(group2) […] or perhaps even better if .simpleGroup() in
EventBuilder would force an append of 'publish to relay1' […] such that fava::publish(myPost) would
not even require the .to_relays()" — and in the same breath the layering rule: "obviously this
doesn't mean that eventbuilder crate knows about simple groups -- the simple groups crate would
'add' functionality to event builder crate."

The chain stays an `EventBuilder`. He refused a wrapper twice in identical words (25950, 25956):
"no, after simple_groups it must remain an event builder -- why does it need to turn into a
wrapper?"

The crate never leaks upward. 36868: "fava shouldn't know simple groups crate exists or shit like
that." And downward it stays narrow — 3222: "ANYTHING THAT IS NOT WITHIN THE CONCERN OF FUCKING
NIP29 IS OUT OF THE FUCKING CONCERN OF THIS FUCKING CRATE."

Typed lifecycle, his own gate (28991): "one typed owner for the full group lifecycle […] so
consumers never construct magic kinds (9007/9002/9009/9021/9001) or raw protocol tags." Then he
folded it back in (30570, a day later): "Fold the `fava-nip29-management` crate into
`fava-simple-groups`. The user explicitly does not want it as a separate crate." No author argument
anywhere: 46427, "the removing author being required from event builder is wanted."

Wiring is an extension trait because he asked for the idiomatic answer (38240: "What would be the
most rust idiomatic way of doing this?") and `use fava_simple_groups::SimpleGroups;` is the linker
touch that makes registration work at all (38255-38263).

Names: 21557 `hosts` -> `relays`; 12583 `state_events` -> `meta_events`; 2878
`SimpleGroup::on(hosts, id)` -> `SimpleGroup::new(id, hosts)`; 3150 `unsave_*` ->
`remove_saved_*`; 3403 one `saved_group_lists(authors)` query replaces the identical saved-group
and saved-relay queries.

## Open

- **Which crate owns the lifecycle constructors.** The brief for this example says `fava_nip29::`,
  but 30570 is his own later message folding `fava-nip29-management` into `fava-simple-groups`, and
  21060 keeps kind-10009 there too ("no NIP-51 crate"). This file uses `fava_simple_groups::` on
  later-beats-earlier. He never re-opened it after the fold; if the rewrite wants one-owner-per-
  primitive back, that is a new decision, not a recovered one.
- **A routed builder handed to `.to(...)`.** The rule "`fava.publish(builder)` uses that route;
  `fava.to(...).publish(builder)` refuses" appears only in an assistant report (26340). He never
  said refuse-vs-merge in his own words.
- **Management publishes still name relays.** `fava.to(group.relays())?.publish(...)` is what the
  REPL does (33734), yet 25843's whole point was that `.simple_group()` makes `.to()` unnecessary.
  Whether lifecycle constructors should also carry the group's route is unsettled.
- **`invite` needs a single relay tag.** The known workaround is `group.relays().next()` (33605,
  33732) — he never chose a shape for it.
- **`create_subgroup` is a name without a contract.** He asked for it (30583: kind 9007, `h`=child,
  `parent`=parent), and it was reverted as wrong (31707: parenting is kind-9002 metadata editing).
  No later statement from him.
- **Forgetting `.with_simple_groups()` fails as a bare panic.** Offered a diagnostic hint on the
  edit, he said (38316) "No, not worth it." The failure is `no selected applier for kind 10009` and
  nothing more. The brief's claim that a loud failure is his ask does not survive the transcript.
- **`SimpleGroupStateEventKind` has six variants and an `ALL`** (8622, 29970); only `Metadata` and
  the admin/member kinds are ever named in his own messages.
