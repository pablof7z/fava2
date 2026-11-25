---
audit_concern: Lifetime and state
audit_crates:
  - fava-routing
audit_subsystem: Router Change Cursors
audit_violation: split-state
audit_summary: "Skipping closed change cursors can discard a router’s final answer and leave the route unfinished."
audit_severity: High
---

# A router's last answer can be lost while the route starts

Routing arms change cursors before reading the initial snapshot, then skips closed cursors. A
closed `fava-live` cursor can still have a pending final update. A custom router that wrote its
answer and closed during the initial read reproduced an empty, unfinished route. No built-in
router was found to use this sequence.
[Cursor creation and skip](../../../../crates/fava-routing/src/lib.rs#L259-L306) ·
[Pending wakes after close](../../../../crates/fava-live/src/lib.rs#L733-L784)

The existing signal test sets a value after routing starts and leaves the source open.
[Existing signal test](../../../../crates/fava-routing/src/tests.rs#L498-L516)

Let a closed cursor deliver any pending wake.

## Reproduction

Standalone binary using Bazel-built libraries at `c64ee034`. It needs no relay connection.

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
