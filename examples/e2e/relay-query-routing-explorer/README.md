# relay query/routing explorer

this app uses public Fava APIs against disposable loopback fixtures. it observes NIP-11, performs an exact signed kind-1 round trip, runs the live-filter subscription scenario in [`QUERY-MILESTONE.md`](QUERY-MILESTONE.md), and runs the real-data routed-read scenarios in [`ROUTING-MILESTONE.md`](ROUTING-MILESTONE.md). output omits event content and secret/public keys.

```console
examples/e2e/relay-query-routing-explorer/run.sh \
  --message "hello from the disposable relay"
```

add up to three explicit read-only relays:

```console
examples/e2e/relay-query-routing-explorer/run.sh \
  --relay wss://relay.damus.io
```

relay reads accept only `wss://`, send one `relay.req` for kind 1, `since=now-3600`, `limit=20`, and give the relay ten seconds to send EOSE. these URLs never enter publication destinations. each event the relay sent prints its id, creation timestamp, and factual `EventRecord::occurrences` from one captured cache snapshot.

`run.sh` delegates to the shared Python launcher in `examples/crates/e2e-support/live`, which owns the declared fixture inputs, fixtures, and app in separate process groups. it starts isolated ordinary, NIP-65 indexer, and fallback relays plus the continuously bound HTTP-503 discovery-failure endpoint; client resets cannot terminate that listener. fixture seeding uses explicit local destinations and a separate Fava assembly; each routed case starts with a fresh `MemoryEventStore`. relay and failure-endpoint readiness and each Fava operation are bounded to ten seconds. one monotonic 300-second deadline covers execution. subprocess creation is shielded, settled, and registered before cancellation can enter cleanup. each controlled command and descendant preserves an inherited ownership descriptor; its EOF witnesses descriptor closure for that controlled tree. cancellation and normal exit retain and signal every owned process group even after its leader exits successfully, allow two seconds before `SIGKILL`, and wait at most one further second for descriptor closure through event-loop readiness rather than a blocking worker. any required fixture exit terminates and fails the app. `check-fixture-lifetime.sh` verifies immediate required-fixture death; `check-supervisor-lifetime.py` verifies cancellation during subprocess creation, an exited leader with a resistant bound descendant, terminal cancellation, and bounded failure when a descriptor never closes; the controlled-process cases confirm owned PIDs and ports are gone. `check-local-relay.sh` remains independent `nak` infrastructure validation. supervision is POSIX-specific (`start_new_session`, `pass_fds`, and `killpg`). the narrow fixture contract requires controlled descendants to preserve the ownership descriptor and remain in their process group; descriptor-scrubbing children and detached sessions are unsupported. EOF is not claimed as generic proof that an arbitrary process group is empty.

routing runs Outbox then Fallback through ordinary `Fava::subscribe` and proves two cases. in both, the first relay the subscription asks is the fallback alone, because Outbox has no cached list yet and fallback does not wait for discovery. with an accepted NIP-65 list on the indexer, Outbox then adds the listed relay and the fallback stays, because routes only grow. an author with no list stays on the fallback alone. failed and empty discovery now select the same route, so neither case distinguishes them. the relays the subscription asks and their replies (`Results::relays`) and actual event occurrences are printed independently. real-run output from before ordered routers (fallback waited for discovery) is retained in [`RUN-LOCAL.log`](RUN-LOCAL.log), [`RUN-PUBLIC.log`](RUN-PUBLIC.log), and [`RUN-FAULT.log`](RUN-FAULT.log).

public surface exercised includes `Fava::{new,routers,subscribe,relays,events,to,shutdown}`, `Routers::{new,with}`, `Outbox::new`, `Fallback::new`, `RelayPool::relay`, `Relay::{nip11,req}`, `ReqItem`, `Request::{new,only_from}`, `LiveFilter::{from,authors}`, `fava_follows::follows`, `Live::{fixed,zip,map,snapshot,changes}`, `Value::{new,live,set}`, `Subscription::{live,next}`, `Item::{RelayAdded,RelayRemoved,Eose,Closed}`, `Results::{events,relays,eose,error}`, `RelayReply::{filters,status,eose,closed}`, `RelayStatus`, `Match::{id,created_at}`, publication delivery observation, and `EventsSnapshot::{record,query}` with `EventRecord::occurrences`.
