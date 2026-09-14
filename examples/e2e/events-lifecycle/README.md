# events lifecycle

this executable constructs the public `Fava` assembly with an application-supplied `MemoryEventStore` and a `ManualClock`, opens one `Subscription` with `fava.subscribe(Filter)`, and drives signed events through ordinary acceptance. the same subscription's `live()` results (`Results::events`, woken by `Live::changed`) observe acceptance, replacement, same-author deletion, and clock-driven expiry. results come from the event cache whatever relay (or none) an event was accepted from; an event the filter does not select advances Events without changing the results, and a bad signature changes neither.

no routers are installed, so the subscription asks no relay and the executable creates no relay connection: relay URLs are only the source each event is accepted from. its unit test separately opens `Request::new(..).only_from(Live::fixed(..))` over a channel transport and checks that the relay moves from `Asked` to `Eosed`, exposes the exact filter, and does not change the events. it does not prove restart retention, Publications, Routing, or external integration.

```console
tools/cargow run -p fava2-events-lifecycle
tools/bazelw run //examples/e2e/events-lifecycle
```
