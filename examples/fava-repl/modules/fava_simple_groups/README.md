# fava_simple_groups

Publish drafts, read content and state, manage membership, and edit saved simple-group lists
in the REPL. A handle supplies its group id and fixed relays for each operation. Ordinary
drafts, events and decrypted inputs are assumed available in the examples.

List the groups bookmarked or administered by people you follow, retaining each person's key,
the actual handle and optional metadata. Feed content from bookmarked, administered or membered
groups through the native feed:

```text
$people = $fava.follows($fava.current_pubkey())
$saved = simple_groups_saved_by($fava, $people)
$admined = simple_groups_admined_by($fava, $people, $group_hosts)
$membered = simple_groups_membered_by($fava, $people, $group_hosts)
$groups = $saved.union($admined)
$list = $groups.with_metadata($fava).start()
$feed = Feed::new($groups.union($membered).content_subscriptions($fava, { kinds: [9, 11], limit: 50 }))
$group_list = SimpleGroupListWidget::new($list)
/hide $list
/expand $group_list
/expand $feed
```

`$group_hosts` is the collection of hosts whose published administrator/member state you want
to read. Each list row is `{ person, group, metadata }`; unknown metadata remains `null` and
keeps the person and handle. Saved-group selection reads public bookmark rows; hosts may disclose
only part of their member lists. The feed owns the reactive sources and paging, with one source
per distinct selected handle.

`SimpleGroupListWidget` displays the existing started list as a live card: group names, ids,
relay hosts and the followed people contributing each group. It combines people for the same
full handle while keeping groups with different relays separate. Groups with known metadata
appear first; others retain their ids and show “metadata unavailable”. The title counts distinct
groups and people. Select its chip with Option-Down and Left/Right, then use PgUp/PgDn or
Home/End to browse the full list. Page size adapts to the available terminal space.
Observed request progress and connection errors remain visible as results arrive.

The widget borrows `$list` at construction and retains the same operation. `$list.live` remains
available for raw attributed rows. `/expand` is an interactive terminal instruction; ordinary
scripts can continue consuming `$list.live` and `$feed.events()`.

The [followed-groups showcase](../../showcase/simple-groups-followed/) runs the same composition
against original signed captures at their original URLs and against public remote relays with
read-only public keys for `_@f7z.io` and `_@fiatjaf.com`.

```text
$group = SimpleGroup::new("goostublargh", [$relay])
$messages = $group.content_subscribe($fava, { kinds: [9, 11], limit: 50 }).start()
$metadata = $group.metadata($fava).0.query.start().live()
$published = $group.publish($fava, $post).start()
$messages
$metadata
```

The configuration record stands in for the Rust callback. Its fields are applied to the fresh
filter the group supplies, preserving that filter's group id and the ordinary live/nested input
bindings. Content reads return the normal subscription builder, with its settings, collector
and widget. Publishing returns the normal publication builder; `start()` returns its id,
which identifies the resulting publication and its progress. Metadata, administrator, and member
reads all return one `{ relay, query }` entry per selected relay in supplied order; each `query`
is a lazy `LatestQuery` tracking the single newest state event on that relay by `(created_at, id)`.

The [content showcase](../../showcase/simple-groups-content/) replays signed public records
without changing their authors, ids, signatures or tags, then writes as a newly generated user.

Read per-relay metadata, administrator, and member snapshots or discover hosted groups:

```text
$metadata_reads = $group.metadata($fava)
$metadata = $metadata_reads.0.query.start()
$admin_reads = $group.admins($fava)
$admins = $admin_reads.0.query.start()
$member_reads = $group.members($fava)
$members = $member_reads.0.query.start()
$hosted = simple_groups_on($fava, $relay).start()
$metadata.live
$admins.live
$members.live
$hosted.live
```

Each per-relay `query` accepts ordinary `LatestQuery` options (`skip_cache()`, `close_on_eose()`,
`with_session(...)`, `use_relays(...)`) before `.start()`, and each started read exposes `.live`,
`.requests()`, `.backfill()`, `.close()`, and `.stop()`. Every decoded snapshot stays `null` until
a state event arrives and retains `event_id` and `relay_pubkey` alongside its decoded state:
`SimpleGroupMetadata` fields, `{ event_id, relay_pubkey, admins: [{ pubkey, roles }] }`, or
`{ event_id, relay_pubkey, members }`. `SimpleGroupMetadata::from_event($event)`,
`SimpleGroupAdmins::from_event($event)`, and `SimpleGroupMembers::from_event($event)` decode
individual state events directly. Discovery rows from `simple_groups_on` pair `relay_pubkey` with
decoded `metadata`.

## Publish one event into several groups

A plain list of handles uses the same native publish method:

```text
$rooms = [$music, $notes]
$id = $rooms.publish($fava, $post).start()
$id
```

The event has both group ids and one id and signature. Its publication targets the union of
the handles' relays.

## Management drafts

The handle exposes `put_user`, `remove_user`, `delete_event`, `create_group`, `delete_group`,
`create_invite`, `update_pin_list`, `join_request` and `leave_request`. Each returns its ordinary
event builder. Pins accept event ids or coordinate strings; `[]` clears the list. A join code
is a string, or `null` for none.

```text
$put = $music.put_user($bob, ["moderator"])
$put_id = $music.publish($fava, $put).start()
$join = $music.join_request("welcome")
$join
```

`edit_metadata` takes the selected `SimpleGroupMetadata` or `null`. Its text setters accept a
string or `null`; its flags take booleans. `supported_kinds` takes a list or `null`, and `parent`
takes an id or `null`. The typed edit supports ordinary `tag`, `set_content` and `created_at`
setters and converts to the same publication path.

```text
$edit = $music.edit_metadata($metadata.snapshot()).name("Music").closed(true)
$edit_id = $music.publish($fava, $edit).start()
```

## Public and private saved-group lists

`List::new()` starts a saved-groups list. `List::from(value)` uses the native `From` implementation
for an `Event` or `Decrypted` value. Public edits preserve the content. Private edits use the
known decrypted rows and the ordinary draft encryption operation.

```text
$saved = List::new().add_group($music).add_relay($relay)
$saved.groups()
$saved.relays()

$known = List::from($decrypted)
$known.groups()
$known.private_groups()
$known.relays()
$known.private_relays()
$edit = $known.remove_private_group($secret).add_private_group($replacement).encrypt($fava)
$edit
```

Group and relay edits have `add_`, `remove_`, `add_private_` and `remove_private_` methods.
`groups()` and `relays()` return public rows; `private_groups()` and `private_relays()` return
encrypted rows, or `null` when encrypted content is unknown (such as on an undecrypted event).
`$decrypted` supplies the original list event and its known plaintext.
`encrypt($fava)` encrypts private edits through the supplied session and returns the editable
list draft for the ordinary publication interface.

The [management and list showcase](../../showcase/simple-groups-management/) proves multi-relay
readback and encrypted-list edits with independent clients. Its ordinary relays record management
requests; effective NIP-29 authorization and state changes require a relay implementing that policy.
