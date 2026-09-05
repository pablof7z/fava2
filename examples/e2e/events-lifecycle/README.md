# Events lifecycle

This executable is the Slice 1 user-shaped proof. It constructs the public
`Fava` assembly with an application-supplied `MemoryEventStore`, opens one
retained `OnlyFrom` raw-event handle, and drives signed events through ordinary
acceptance. The same handle observes occurrence qualification, replacement,
same-author deletion, and clock-driven expiry.

It creates no relay connection: relay URLs are factual occurrence inputs. It
does not prove restart retention, Publications, Routing, Mosaico integration,
or the complete MVP.

Run with either build graph:

```console
tools/cargow run -p fava2-events-lifecycle
tools/bazelw run //examples/e2e/events-lifecycle
```
