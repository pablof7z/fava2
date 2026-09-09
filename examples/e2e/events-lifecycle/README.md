# events lifecycle

this executable constructs the public `Fava` assembly with an application-supplied `MemoryEventStore`, opens one retained `Query<Event>` with `Query::only_from`, and drives signed events through ordinary acceptance. the same `Subscription` observes occurrence qualification, replacement, same-author deletion, and clock-driven expiry through `snapshot().accepted().values()` and `live().changed()`.

it creates no relay connection: relay URLs are factual occurrence inputs. it does not prove restart retention, Publications, Routing, or external integration.

```console
tools/cargow run -p fava2-events-lifecycle
tools/bazelw run //examples/e2e/events-lifecycle
```
