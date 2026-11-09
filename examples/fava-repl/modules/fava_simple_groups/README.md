# fava_simple_groups

REPL bindings for simple-group handles. Construct a handle from its id and relay collection,
publish a draft through it, and read its content and current metadata.

```text
$group = SimpleGroup::new("goostublargh", [$relay])
$messages = $group.content_subscribe($fava, { kinds: [9, 11], limit: 50 }).start()
$metadata = $group.metadata($fava)
$published = $group.publish($fava, EventBuilder::new().kind(9).set_content("hello")).start()
```

The configuration record stands in for the Rust callback. Its fields are applied to the fresh
filter the group supplies, preserving that filter's group id and the ordinary live/nested input
bindings. Content reads return the normal subscription builder, with its settings, collector
and widget. Publishing returns the normal publication builder; `start()` returns its id,
and `$fava.publication(id)` reads its progress. Metadata is the
native live optional value, null until a state event arrives. `wait!($metadata != null)` waits
before reading fields such as `$metadata.name`.

The [content showcase](../../showcase/simple-groups-content/) replays signed public records
without changing their authors, ids, signatures or tags, then writes as a newly generated user.
