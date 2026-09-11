# implemented query milestone

the owned relay receives five controlled signed events through `Fava::to(...).publish(...)`: notes from direct, old-follow, and new-follow authors, then the viewer's kind-3 list naming old-follow and its replacement naming new-follow. the replaceable events use one captured base timestamp and `base + 1`; no wait establishes ordering. after each list is published, a `relay.req` for the viewer's kind-3 lists checks that the owned relay itself sends that list.

one retained subscription reads kind-1 notes whose authors are one live set, the union of three branches built with `Live::zip` and `Live::map`: `Live::fixed({direct})`, a `Value` holding direct (a duplicate), and `fava_follows::follows(viewer)`, the keys named by the viewer's current kind-3 list. the note filter is `LiveFilter::authors` of that set, and `Request::only_from` asks only the owned relay. the duplicate fixed/live key demonstrates author deduplication without changing the first result. `follows` is an ordinary routed subscription; this assembly installs no routers, so it reads the lists from the cache, where the app's own publications already are.

the same subscription proves three states:

1. initial: exactly direct + old-follow; the stored new-follow note is excluded;
2. follow replacement: exactly direct + new-follow; old-follow retracts;
3. live author update from direct to old-follow: exactly direct + old-follow + new-follow, because the fixed direct branch remains selected.

each state also requires an `Item::Eose` from the owned relay after the change, so the relay has answered the request as it stands; an `Item::Closed` or a `Results::relays` entry with a CLOSED message is an error. output uses `Subscription::live().snapshot().events` (`Match::id`, `Match::created_at`) and `EventRecord::occurrences` from one cache snapshot to print only role, event id, timestamp, and factual occurrences.

optional relay reads remain read-only and bounded to zero through three explicit `wss://` relays, kind 1, one hour, limit 20, and ten seconds. writes only target the loopback fixture.
