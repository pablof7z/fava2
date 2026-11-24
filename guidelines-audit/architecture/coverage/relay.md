# Relay, pool, and transport ownership review

Reviewed `c64ee034`. `fava-relay-pools` supplies the same relay for a URL. `fava-relay` owns what
that relay is asked to do, which requests it can share, and what the relay sent in reply.
`fava-transport-websocket` handles network I/O. `fava-transport-mock` is a controllable substitute
used by tests and some terminal demonstrations. Those are distinct jobs. The problems below
occur inside those responsibilities or at their handoff.
[Product boundary](../../../docs/specs/boundaries.md#L267-L319) ·
[Relay design](../../../docs/specs/relays.md#L1747-L1837) ·
[Inventory](../inventory.md#rust-source-checklist)

## New findings

- [Relay notices stop at the decoder](../findings/relay/relay-notices-stop-at-the-decoder.md)
- [Request planning repeats its coverage walk](../findings/relay/request-planning-repeats-its-coverage-walk.md)
- [Unchanged relay requests still rebuild status](../findings/relay/unchanged-relay-requests-still-rebuild-status.md)
- [Releasing one request wakes the relay twice](../findings/relay/releasing-one-request-wakes-the-relay-twice.md)
- [Folding checks every request again for each candidate](../findings/relay/folding-checks-every-request-again-for-each-candidate.md)
- [Relay state wakes readers while holding state locks](../findings/relay/relay-state-wakes-readers-while-holding-state-locks.md)
- [Mock answers can outlive their connection](../findings/relay/mock-answers-can-outlive-their-connection.md)
- [Mock traffic switching can split one write between observers](../findings/relay/mock-traffic-switch-can-split-one-write.md)
- [WebSocket write completion has two copies](../findings/relay/websocket-write-completion-has-two-copies.md)

The earlier review's unbuilt authentication, absent invalid-event tally, partial-reply accounting,
duplicate event delivery and shared-send findings were checked again. They remain separate from
the new observations. In particular, moving event verification into the socket or the relay
would give another crate a job that `fava-events` already owns.
[Authentication](../../connections-and-delivery/authentication-is-unbuilt.md) ·
[Invalid-event tally](../../connections-and-delivery/invalid-event-total-is-unbuilt.md) ·
[Partial replies](../../connections-and-delivery/partial-relay-answer-remembered.md) ·
[Duplicate acceptance](../../connections-and-delivery/relay-acceptance-reported-twice.md) ·
[Shared sends](../../connections-and-delivery/duplicate-send-sharing.md)

## Source and operation coverage

The 16 tracked Rust files contain 13 production or support implementation files and three
test-only files. Five implementation files also contain inline tests. The syntax inventory
reports 121 authored functions and methods in the production crates and 52 in the test transport
implementation. It also reports 196 authored test functions, methods, step definitions, and
helpers. Counts include trait method declarations and omit generated code. The grouped rows
cover the authored operations by range. A declaration-only module is listed even when its
count is zero.

| `fava-relay` source | Operations and decisions checked | Observed judgment |
| --- | --- | --- |
| [Crate root](../../../crates/fava-relay/src/lib.rs#L1-L26) · [Swift feature](../../../crates/fava-relay/src/uniffi.rs#L1-L11), 0 | Exports, Nostr message types, relay handles, setup constant, Swift `AnyTransport` marker. | The Swift object carries the same injected transport. No separate I/O or relay policy. |
| [Filter coverage](../../../crates/fava-relay/src/cover.rs#L8-L218), 8 | `fields`, `all_fields`, `without`, `intersect`, `common_values`, `covers`, `subtract`, `absorb`. Compare set fields, exact time windows, limits, and single-field unions. | Wire sharing needs a filter-to-filter comparison. Event matching in `fava-primitives` answers a different question. Keep sharing policy here. |
| [Request identity and progress](../../../crates/fava-relay/src/requests.rs#L16-L191), 9 | `wire_id`, `parse_id`, `one_filter`, `covered`, `new`, `held`, `progress_of`, `refresh`, `set_wire_progress`. One holder relation, stored on wire requests; one derived aggregate for each caller. | Keep one holder relation. A caller's aggregate status and each wire request status have separate purposes. The replacement coverage walk repeats part of planning. |
| [Plan, clean up, and move demand](../../../crates/fava-relay/src/requests.rs#L194-L421), 8 | `coverable`, `open`, `absorb_pending`, `plan`, `tidy`, `reap_folds`, `place`, `take_late`. Owns candidate preference, pending deadline, attachment before detachment, and ordered late end-of-history notice. | Keep one planning path for opening and refiltering. The unchanged path still does avoidable work in the outer caller. |
| [Combine and reset requests](../../../crates/fava-relay/src/requests.rs#L423-L669), 9 | `in_fold`, `foldable`, `fold`, `complete_fold`, `start_folds`, `start_fold_for`, `filters_held`, `release`, `reset`. Owns eligibility, replacement and refusal lifetime, and equal-filter merge on reconnect. | The user accepted different handling for shared and sole-holder requests. Keep the rule here and simplify repeated lookups. |
| [Request and send handles](../../../crates/fava-relay/src/relay.rs#L20-L410), 10 | Options default; `Req` progress, update and drop; `SendHandle` progress, release, polling and drop; `SendReply` polling; `release_send`. | Release has a distinct job from drop because a written send can still hear a reply. Shared sends and overlapping cancellation state are part of the earlier shared-send finding. |
| [Relay construction and public routes](../../../crates/fava-relay/src/relay.rs#L412-L858), 11 | Inner drop; both constructors; send, request, subscriptions, transport, URL, connection, error and document. | Registry and active handles have separate lifetimes. The task uses a weak owner while idle. All application entry points use the same relay demand paths. |
| [Document, demand and snapshots](../../../crates/fava-relay/src/relay.rs#L861-L963), 5 | Fetch on first observation and later connection, reject a late result, retain a previous document on transport failure, detach, publish status, and place demand. | Transport owns HTTP and the relay owns refresh policy. The connection observer is not a reason to open a socket. Snapshot work and wake timing warrant changes above. |
| [Connection task and send/request writer](../../../crates/fava-relay/src/relay.rs#L965-L1303), 12 | `run`, `until`, `set_connection`, `failed_attempt_wait`, `wait_to_reconnect`, `note_send_attempt`, `discard_cancelled`, `disconnect_pending`, `has_demand`, `has_session_work`, `disconnect_requests`, `write_pending`. | One owner decides connection demand and retries. While connected, cleanup can remain after ordinary demand ends, so the two predicates have different jobs. The write pass sends replacements before old requests close. |
| [Incoming relay messages](../../../crates/fava-relay/src/relay.rs#L1305-L1475), 4 | `receive_progress`, `event_seen`, `receive`, `emit`. Routes answers and records arrivals through the shared event input. | End-of-history and closure wait behind earlier arrivals; event callbacks use the verified result and protocol callbacks run outside the request lock. Notice delivery stops here. |
| [Transport interface](../../../crates/fava-relay/src/transport.rs#L11-L123), 7 | Error construction and formatting; connection `write`, `close`, `on_traffic`; transport `connect`, `document`. | A narrow socket boundary preserves one reconnect and protocol owner. A transport without raw text has one useful default error. |
| [Wire message codec](../../../crates/fava-relay/src/wire.rs#L6-L229), 4 | Error construction and formatting, `encode`, `decode`. Defines outgoing request/send/close and the corresponding incoming message forms. | `fava-relay` defines Nostr frames and delegates event and filter JSON to `fava-primitives`. The production transport calls that codec rather than maintaining another copy. |

| Other reviewed source | Operations and decisions checked | Observed judgment |
| --- | --- | --- |
| [Pool](../../../crates/fava-relay-pools/src/lib.rs#L16-L128) · [Swift builder](../../../crates/fava-relay-pools/src/uniffi.rs#L11-L28), 8 | `req_debounce`, `build`, `builder`, `relays`, `open_requests`, `relay` and both Swift builder methods. The pool writes URL membership while `fava-relay` writes the state behind each handle. | Creation needs one serial writer. The live aggregate reads each relay's list and stores no competing count. The Rust constructor and Swift projection share the same configuration. |
| [WebSocket transport](../../../crates/fava-transport-websocket/src/lib.rs#L7-L69) · [Swift factory](../../../crates/fava-transport-websocket/src/uniffi.rs#L7-L15), 4 | Constructor, `connect`, HTTP document fetch, Swift factory. HTTP status and deadline, frame transport handoff. | The HTTP implementation owns URL scheme, status and byte decoding. It does not trigger refresh or connection demand. |
| [WebSocket session and switches](../../../crates/fava-transport-websocket/src/connection.rs#L11-L176), 15 | Six observer implementations and three declarations; session stop, connection drop, close error, transport write/close and traffic switch. | Plain mode omits callback lookup during I/O as requested. Stop and mode-change signals have different uses: the former interrupts command waits, the latter also chooses the reader and writer mode. |
| [WebSocket socket work](../../../crates/fava-transport-websocket/src/connection.rs#L178-L412), 7 | `write_loop`, `read_loop`, `open`, `run_writer`, `writer_task`, `run_reader`, `reader_task`. | One socket input and output pipeline. Switching both directions is required for the public contract. The output result procedure is duplicated inside its own pipeline. |
| [Mock setup and delivery](../../../crates/fava-transport-mock/src/lib.rs#L43-L355), 20 | Registry, traffic recording, offline and default controls, `open_session`, simulated `connect` and document, queues, relay state, observer helpers, delivery and automatic answers. | The simulated relay registry and client relay pool own different objects. The fake's request-answer task can address a later session because it resolves by relay instead of the original session. |
| [Mock relay controls and answers](../../../crates/fava-transport-mock/src/lib.rs#L357-L557), 20 | Stored history, new arrivals, cap, strays, silent/refuse, held work, document, connect count, disconnect, reply, stepped queues, override resolution and both automatic replies. | Signals and held answers let tests control work. `matches_filter` is reused. Backfill selection here simulates the server, and is separate from the client cache. The `CLOSE` and traffic semantics need tighter session ownership. |
| [Mock gates and writer](../../../crates/fava-transport-mock/src/lib.rs#L560-L763), 12 | Connect grant/refusal; write inspection/completion; document reply; connection error and relay-text encoding; receive and stepped handoff; writer close/traffic/write. | Manual gates make integration timing controllable. Outgoing raw text uses the shared codec. Synthesized incoming text represents the typed message for the fixture's raw monitor. Production decoding stays in `fava-relay`. |

## Where the results are used

| Caller | Role and boundary |
| --- | --- |
| `fava` | Builds one pool with the shared event input and injects a lookup into `fava-subscriptions` and `fava-publications`. It assembles the owners without deciding connection demand. [Assembly](../../../crates/fava/src/lib.rs#L199-L226) |
| `fava-subscriptions` | Chooses which per-relay requests the logical app subscription currently holds. Stores recent checks and optional close-after-answer policy. Calls `Relay::request` and `Req::set_filters`. `fava-relay` then decides how many wire requests serve the demand. [Check and close policy](../../../crates/fava-subscriptions/src/lib.rs#L303-L344) · [Real request calls](../../../crates/fava-subscriptions/src/lib.rs#L707-L776) |
| `fava-publications` | Starts a send per intended relay. Reads attempt progress and owns the decision to release delivery after acceptance elsewhere. The relay owns connection attempts and the wire answer. [Delivery calls](../../../crates/fava-publications/src/lib.rs#L1176-L1220) |
| `fava-feed` | Reads connection and request progress to show status and decide pagination. It does not connect relays or combine wire filters. [Status interpretation](../../../crates/fava-feed/src/lib.rs#L857-L879) |
| `fava-repl` | Uses normal relay state and the optional transport handle to follow live raw traffic. It owns the retained transcript and how text is presented. [Traffic capture](../../../examples/fava-repl/modules/fava_relay/traffic.rs#L574-L655) |
| Swift showcase | Reads the `fava-relay-pools` live sum through a thin `fava` binding. The count includes entries still held in the relay's published list, including pending ones. It is not a second connection registry. [Swift binding](../../../crates/fava/src/uniffi.rs#L130-L134) · [Reader](../../../examples/fava-showcase/ios/Sources/Tabs.swift#L157-L173) · [Meaning of relay list entries](../../../docs/specs/relays.md#L1727-L1732) |

## Checked behavior and remaining limits

- Read the complete implementation modules grouped above. The `fava-relay` inline tests cover
  26 authored operations, its integration file 109, and its shared-scenario bindings 34. The
  `fava-relay-pools` inline tests cover six authored operations, `fava-transport-websocket` inline
  and separate tests ten, and `fava-transport-mock` inline tests eleven. These are test inventory
  counts, with representative tests traced to source decisions. [Relay integration cases](../../../crates/fava-relay/tests/relay.rs) ·
  [Shared scenarios](../../../crates/fava-relay/tests/features/request_grouping.feature) ·
  [WebSocket switch and close cases](../../../crates/fava-transport-websocket/src/connection/tests.rs)
- Fresh Bazel tests passed for all ten targets under `//crates/fava-relay/...`,
  `//crates/fava-relay-pools/...`, `//crates/fava-transport-websocket/...`, and
  `//crates/fava-transport-mock/...`. A separate `--//:uniffi` build passed for all four library
  targets. This checks the compiled Rust feature paths. No new Swift runtime or live-relay
  measurements were run, and the standalone findings are source checks.
- Work scaling in the planner, connection delays under concurrent changes, and the mock's
  fidelity under redesigned ownership remain unmeasured. Authentication has a separately
  documented missing path. The old 30-second same-connection retry is still stated in a relay
  assumption, while the current send loop and public Rust contract only rewrite on reconnect.
  Reconcile the intended retry rule before adding machinery. [Older assumption](../../../docs/specs/relays.md#L1256-L1269) ·
  [Current send contract](../../../crates/fava-relay/src/relay.rs#L227-L234) ·
  [Current writer](../../../crates/fava-relay/src/relay.rs#L1194-L1220)
