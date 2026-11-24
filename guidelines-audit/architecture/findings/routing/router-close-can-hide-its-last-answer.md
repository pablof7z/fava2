# A router's last answer can be lost while the route starts

**Reproduced through the public router and route operations.** Routing arms each change cursor
before its initial read. After that read, it skips any cursor reporting that its source has
closed. A `fava-live` cursor can report closed and still have a final, unseen update. If one
router writes the final destination and closes after the first read took its snapshot, routing
skips the pending last wake. The route can stay empty and unfinished even though its router has
a final answer. No built-in router exhibiting this sequence was identified in this pilot.
[Cursor creation and skip](../../../../crates/fava-routing/src/lib.rs#L259-L306) ·
[Pending wakes after close](../../../../crates/fava-live/src/lib.rs#L733-L784)

The run linked the current Bazel-built libraries and used a temporary custom router. Its first
memory snapshot was empty, then its source set one relay and closed before returning the
earlier snapshot. The route reported `finished=false destinations=0`. The existing signal test
sets a value after routing has already started and leaves its source open.
[Existing signal test](../../../../crates/fava-routing/src/tests.rs#L498-L516)

**Keep or cut.** Check what happened before the cursor closed. The first route read must see the
final value, or the ordinary change cursor must still deliver its pending wake. Keep the
`fava-live` cursor's existing distinction between “no more writes” and “no unseen update.”

## Reproduction

This standalone binary was linked against the Bazel-built `fava-live`, `fava-primitives`,
`fava-routing` and `tokio` libraries at `c64ee034`, with their normal transitive dependencies.
It needs no relay connection. A Tokio runtime is present so that a corrected routing owner can
start its normal wake task. The assertions record the current outcome.

```rust
use fava_live::{Changes, Value};
use fava_primitives::RelayUrl;
use fava_routing::{
    Destination, FavaRouting, RouteRequest, Router, RouterObservation, RouterWork, Routers,
};

struct RouterExample;

impl Router for RouterExample {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(Work(Value::new(None)))
    }
}

struct Work(Value<Option<RelayUrl>>);

impl RouterWork for Work {
    fn changes(&self) -> Option<Changes> {
        Some(self.0.live().changes())
    }

    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let relay = self.0.snapshot().as_ref().clone();
        if relay.is_none() && !self.0.is_closed() {
            self.0
                .set(Some("wss://final.example".parse().unwrap()))
                .unwrap();
            self.0.close();
        }
        let finished = relay.is_some();
        RouterObservation {
            destinations: relay
                .into_iter()
                .map(|relay| Destination {
                    relay,
                    filters: Vec::new(),
                    covers: Default::default(),
                })
                .collect(),
            finished,
        }
    }
}

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    runtime.block_on(check_route());
}

async fn check_route() {
    let routing = FavaRouting::new();
    routing.install(Routers::new().with(RouterExample));
    let route = routing.route(RouteRequest::read([]));
    tokio::task::yield_now().await;
    let state = route.snapshot();
    println!(
        "returned route: finished={} destinations={}",
        state.finished(),
        state.destinations().len(),
    );
    assert!(!state.finished());
    assert!(state.destinations().is_empty());
}
```
