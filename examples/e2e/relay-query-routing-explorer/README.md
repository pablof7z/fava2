# relay query/routing explorer

this app uses public Fava APIs against disposable loopback fixtures. it observes NIP-11, performs an exact signed kind-1 round trip, runs the retained typed-query scenario in [`QUERY-MILESTONE.md`](QUERY-MILESTONE.md), and runs the real-data routed-read scenarios in [`ROUTING-MILESTONE.md`](ROUTING-MILESTONE.md). output omits event content and secret/public keys.

```console
examples/e2e/relay-query-routing-explorer/run.sh \
  --message "hello from the disposable relay"
```

add up to three explicit read-only relays:

```console
examples/e2e/relay-query-routing-explorer/run.sh \
  --relay wss://relay.damus.io
```

relay reads accept only `wss://`, use kind 1, `since=now-3600`, `limit=20`, and a ten-second initial-response deadline. these URLs never enter publication destinations. each result prints event id, creation timestamp, and factual `EventRecord::occurrences` from one captured snapshot.

`run.sh` delegates to the shared Python launcher in `examples/crates/e2e-support/live`, which owns the declared fixture inputs, fixtures, and app in separate process groups. it starts isolated ordinary, NIP-65 indexer, and fallback relays plus the continuously bound HTTP-503 discovery-failure endpoint; client resets cannot terminate that listener. fixture seeding uses explicit local destinations and a separate Fava assembly; each routed case starts with a fresh `MemoryEventStore`. relay and failure-endpoint readiness and each Fava operation are bounded to ten seconds. one monotonic 300-second deadline covers execution. subprocess creation is shielded, settled, and registered before cancellation can enter cleanup. each controlled command and descendant preserves an inherited ownership descriptor; its EOF witnesses descriptor closure for that controlled tree. cancellation and normal exit retain and signal every owned process group even after its leader exits successfully, allow two seconds before `SIGKILL`, and wait at most one further second for descriptor closure through event-loop readiness rather than a blocking worker. any required fixture exit terminates and fails the app. `check-fixture-lifetime.sh` verifies immediate required-fixture death; `check-supervisor-lifetime.py` verifies cancellation during subprocess creation, an exited leader with a resistant bound descendant, terminal cancellation, and bounded failure when a descriptor never closes; the controlled-process cases confirm owned PIDs and ports are gone. `check-local-relay.sh` remains independent `nak` infrastructure validation. supervision is POSIX-specific (`start_new_session`, `pass_fds`, and `killpg`). the narrow fixture contract requires controlled descendants to preserve the ownership descriptor and remain in their process group; descriptor-scrubbing children and detached sessions are unsupported. EOF is not claimed as generic proof that an arbitrary process group is empty.

routing proves three outcomes through ordinary `Fava::subscribe`: an accepted NIP-65 proposal suppresses the retained fallback proposal; processed EOSE without an accepted list genuinely selects fallback without claiming relay-wide absence; controlled failed discovery also selects fallback while retaining its interruption. selected destination reasons/contributors and actual event occurrences are printed independently. final real-run output is retained in [`RUN-LOCAL.log`](RUN-LOCAL.log), [`RUN-PUBLIC.log`](RUN-PUBLIC.log), and [`RUN-FAULT.log`](RUN-FAULT.log).

public surface exercised includes `Fava::{new,with_routing,subscribe,relay_document,to,shutdown}`, `Routers::new().with`, `Outbox::new`, `Fallback::new`, `Query::{events,only_from,fixed,live}`, `Query::{flat_map,authors}`, `Subscription::{snapshot,live}`, routed `SubscriptionSource::route`, `Route::{snapshot,live}`, `RouteState::{routers,destinations,supporting_work,failure}`, `RouterState::{id,inputs,contribution}`, `RouteInputState::{query,sources,associations}`, `SelectedDestination::{relay,reasons,attributions}`, query/source outcome accessors, `ValueAssociation::accepted_record`, publication delivery observation, and `EventRecord::occurrences`.
