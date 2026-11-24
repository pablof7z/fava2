# Foundations findings

These findings came from the nine-package source review. It traced each crate's operations,
state and callers. Two findings were also reproduced through the public APIs in a temporary
Bazel binary. [Coverage and verification](../../coverage/foundations.md)

- [A relay URL can change its address when rendered](relay-url-text-changes-its-address.md)
- [Collecting live views computes an input before anyone reads it](collecting-live-views-computes-an-unread-input.md)
- [Reading a derived value checks the same sources again for closure](derived-snapshots-repeat-the-dependency-walk.md)
- [A fixed wake cursor rebuilds its inputs after each wake](fixed-wake-cursors-rebuild-their-inputs.md)
- [An owned event is copied when it becomes a draft](event-draft-copies-the-event-it-consumes.md)
- [Event construction repeats one tag insertion rule](builder-repeats-tag-insertion-policy.md)
- [A one-off filter can index tags on an event it already rules out](nonmatching-events-still-build-tag-indexes.md)
