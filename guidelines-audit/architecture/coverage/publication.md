# Publication ownership and complexity review

Reviewed at `c64ee034`. `fava-publications` owns the intent to publish an event and the changes
to its signing, destination and delivery facts. `fava-publications-store-json` persists that
receipt in files. `fava-publications-store-memory` retains the same receipt for callers that want
an in-process store. The same record is the input to either store and the source of live progress.
[Publication design](../../../docs/specs/publications.md#design) ·
[User storage boundary](../../../docs/specs/boundaries.md#L1081-L1086) ·
[Package and source inventory](../inventory.md)

## New findings

- [Unchanged publications are saved again](../findings/publication/unchanged-publications-are-saved-again.md)
- [One routing answer is saved in two parts](../findings/publication/one-routing-answer-is-committed-in-two-parts.md)
- [Routine publication updates walk unrelated history](../findings/publication/publication-projections-walk-unrelated-history.md)
- [Retry can use an acceptance the publication did not record](../findings/publication/retry-uses-a-second-answer-fact.md)
- [A publication callback can block its own reader](../findings/publication/publication-callback-can-block-its-own-reader.md)
- [Reopening schedules work for finished receipts](../findings/publication/reopening-schedules-work-for-finished-receipts.md)
- [Sending copies the event once per destination](../findings/publication/sending-copies-the-event-record-for-each-destination.md)
- [Delivery reconsiders every target after each answer](../findings/publication/delivery-reconsiders-every-target-after-each-answer.md)
- [Reading a publication record from Swift copies its retained receipt](../findings/publication/swift-record-reads-copy-the-receipt.md)

Earlier findings checked again include [store errors advertised by stop and answer](../../connections-and-delivery/publication-errors-that-cannot-happen.md),
[startup failure after a damaged JSON write](../../connections-and-delivery/one-broken-publication-blocks-startup.md),
[zero destinations](../../connections-and-delivery/publication-with-no-destination.md),
[live changes lost on router completion](../../connections-and-delivery/a-running-publication-can-miss-new-relays.md),
[duplicate relay acceptance reporting](../../connections-and-delivery/relay-acceptance-reported-twice.md),
[unimplemented `done_when`](../../decisions/publication-success-option.md), and the
[copy made when routing opens](../findings/routing/publication-route-copies-its-existing-snapshot.md).
They are kept as separate findings. A relay's verdict and the publication's required success
policy are separate product questions.

## Source and authored operations covered

The five Rust source files contain **67 authored production callables**. The default targets
contain 54, and the Swift setting adds 13. Counts include private functions and declared trait
methods. The Rust syntax inventory counts 62 additional inline test/helper callables and the
two modules contain 28 named tests. The feature generates binding code. This record covers the
authored declaration, mapper and use sites, and the feature-enabled Rust build. It does not
substitute a count of compiler-generated Swift symbols or an iPhone run.
[fava-publications build](../../../crates/fava-publications/BUILD.bazel) ·
[fava-publications-store-json build](../../../crates/publications-store/json/BUILD.bazel) ·
[fava-publications-store-memory build](../../../crates/publications-store/memory/BUILD.bazel)

| Source range | Callables | What the code owns and review conclusion |
| --- | ---: | --- |
| [Publication identity](../../../crates/fava-publications/src/lib.rs#L21-L75) | 4 | `allocate`, `fmt`, `serialize`, `deserialize`. The publication gets an ID under `publish`, independent of the event ID. Stores and readers use it. The shared ID representation is a deliberate current choice, including the readable hex value in the terminal. Physical path stays with the adapter. No extra identity owner found. |
| [Relay outcomes and derived receipt facts](../../../crates/fava-publications/src/lib.rs#L77-L207) | 7 | `RelayAnswer::fmt`, `status`, `is_terminal`, `accepted_relays`, `with_accepted`, `deliveries`, `unanswered_relays`. Each result derives from the existing record. Terminality belongs here and both the JSON adapter and readers consume it. The set of accepted relays for events is a projection. The retry task's separate flag is the exception. |
| [Signing display and error wrapper](../../../crates/fava-publications/src/lib.rs#L209-L283) | 5 | `SignatureState::fmt`, `serialize_display`, `signature_state`, `StoreFailure::{new, fmt}`. The error is live state and separate from the persistent receipt. UI text is a projection of those facts. No second signing policy found here. |
| [Persistence, delivery dependencies and admission errors](../../../crates/fava-publications/src/lib.rs#L285-L387) | 6 | Both declarations of `load` and `save` and their forwarding impls through `Arc`, `Delivery::new`, `PublishError::fmt`. The adapter owns data representation and physical retention. The core owns typed facts and the initial save decision. The relay lookup only needs a URL in current wiring. |
| [Open, wire, restore and bind](../../../crates/fava-publications/src/lib.rs#L388-L625) | 7 | `open`, `on_stop`, `on_event`, `on_intended_relays`, `restore_events`, `start_delivery`, `bind_signer`. Load is intentionally silent. Assembly wires the event consumer and drains restored input before routers and delivery start. The active producer set and bound per-publication signer are intentionally outside the saved record. Starting all restored tasks and scanning unrelated receipts for projection are findings. |
| [Admit, read, answer and stop](../../../crates/fava-publications/src/lib.rs#L627-L772) | 4 | `publish`, `publication`, `answer`, `stop`. Check scope, finalize through the builder, verify the chosen signer matches the author if signing is needed, persist first, retain a live view. The first factual answer stays. Scope owns the delivery permission test. Terminal receipts remain readable. Repeat writes and misleading `Result` values are findings. |
| [Commit and hand off changed facts](../../../crates/fava-publications/src/lib.rs#L774-L885) | 5 | `change`, `update`, `emit_stop`, `emit_intended`, `emit`. One lock orders receipt changes and the event worker handoff. Read-only progress wakes after commit and after unlock. Handoffs to arbitrary callbacks under the lock are a separate problem. Intended relays remain a function of the records rather than an independently edited plan. |
| [Task registration, completion and delivery](../../../crates/fava-publications/src/lib.rs#L887-L1097) | 4 | `resume`, `finish_delivery`, `deliver`, `record_relay_answer`. The runner registry permits one task per intent. Polling a pending signer, route and relay answers concurrently lets independent work proceed. Removing the runner and then checking for a signer covers a binding that landed while the task was finishing. A separate acceptance signal and repeated dispatch scans are findings. |
| [Signing, applying routes and sending](../../../crates/fava-publications/src/lib.rs#L1099-L1221) | 5 | `signed_event`, `add_targets`, `apply_route`, `start_sends`, `wait_for_send`. Signer supplies the signature, routers supply picks, relays own connection attempts and wire results. The publication session keeps its own factual answers, which are separate from relay-send lifetimes. Publication combines accepted-elsewhere with the user's 20-attempt rule. Double route saves and whole-event copies are findings. |
| [Swift store and receipt projection](../../../crates/fava-publications/src/uniffi.rs#L13-L109) | 12 | Store string description, eight publication record field/result methods plus its ID access, and `PublicationState::{record, signature}`. Calls to `deliveries`, `is_terminal`, `accepted_relays`, `unanswered_relays` and `signature_state` use Rust's implementations. The latest spec deliberately projects signature and row text for the UI. Swift `record()` copies the retained receipt. |
| [JSON storage](../../../crates/publications-store/json/src/lib.rs#L9-L69) | 4 | `new`, `path`, `load`, `save`. The path and file I/O live in the adapter. It asks the owning record whether it is terminal, so retention uses the same rule. A missing directory loads empty, malformed files abort the load, and the write goes directly to the file. The existing damaged-file finding holds. |
| [Swift JSON factory](../../../crates/publications-store/json/src/uniffi.rs#L1-L16) | 1 | `uniffi_json_publication_store` creates the same Rust adapter through its ordinary constructor. The empty marker implementation conforms to the shared Swift store handle. No independent persistence policy found. |
| [Volatile storage](../../../crates/publications-store/memory/src/lib.rs#L1-L42) | 3 | `new`, `load`, `save`. Stores each receipt by ID, including terminal receipts. Its different retention is allowed by the store contract. The adapter owns that choice. Its normal terminal consumer is an app that wants volatile publication storage. |

## State, readers and cross-crate boundaries checked

| State or decision | Writer and readers | Ownership judgment |
| --- | --- | --- |
| Resolved scope and active signer | `fava` resolves the current or selected session and supplies it. `fava-scope` decides relay work, router participation and delivery-path availability. `fava-publications` admits the record and binds a current signer or later matches one to a loaded event's author. | Resolving a session and asking its signer to sign are distinct. A saved author's public key and the acting session key can differ for a republished signed event. Keeping both preserves facts. [Caller](../../../crates/fava/src/lib.rs#L575-L590) · [Login binding](../../../crates/fava/src/lib.rs#L250-L267) · [Scope](../../../crates/fava-scope/src/lib.rs) |
| Event preparation and later signature | `fava-event-builder` computes the finalized draft. `fava-signer` owns its signature and waiting. `fava-publications` attaches it to the fixed event and publishes the next receipt. | `Signer::sign(draft)` finalizes and signs a fresh event, so it cannot replace fixed-event signature delivery. No independent event-ID computation exists in publication delivery. [Signer contract](../../../crates/fava-signer/src/lib.rs#L21-L73) · [Publication admission](../../../crates/fava-publications/src/lib.rs#L644-L680) |
| Current targets and wire activity | `fava-routing` derives available destinations. `fava-publications` extends the durable plan and starts relay work. `fava-relay` owns active attempt count, connection, send and the actual reply. Its reply can outlive active retry demand on that connection. | Durable targets and one run's started relays have distinct lifetimes. Letting them share one owner does not require collapsing their representation. The code still performs unnecessary repeated work to compare them. [Routing consumer](../../../crates/fava-publications/src/lib.rs#L1134-L1198) · [Relay send lifetime](../../../crates/fava-relay/src/relay.rs#L228-L257) · [Release](../../../crates/fava-relay/src/relay.rs#L320-L361) |
| Event admission and current intended relays | Publication transitions send events, stop IDs and derived intended relay unions. `fava` connects those callbacks to `fava-events`; its worker interprets the inputs before the cache and readers use them. | Two physically distinct maps represent durable publication intent and a read-facing projection. Publication owns the plan and the cache's use of it stays with reader and event owners. The projection should be derived without walking unrelated receipt history. [Startup wiring](../../../crates/fava/src/lib.rs#L178-L226) · [Event input](../../../crates/fava-events/src/lib.rs#L120-L156) · [Approved split](../../../docs/specs/publications.md#L1413-L1425) |
| Store and progress readers | The publication owner orders updates. Both store implementations consume its record. `fava` returns `Live<PublicationState>` and forwards stop. The terminal uses the memory adapter. The Swift apps use the JSON adapter and the normal live state. | Adapters deliberately keep or remove terminal data differently. Presentation may format the factual values. `fava` does not reimplement admission or progress changes. [Facade](../../../crates/fava/src/lib.rs#L455-L473) · [Terminal assembly](../../../examples/fava-repl/init.fava#L16-L20) · [Swift assembly](../../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L98-L106) · [Latest Swift design](../../../docs/specs/swift-bindings.md#L949-L955) |

## Evidence and limits

The fresh Bazel run used `tools/bazelw test //crates/fava-publications/... //crates/publications-store/... --nocache_test_results --repository_disable_download --keep_going --test_output=errors`.
All five test targets passed: `fava-publications` documentation and unit tests,
`fava-publications-store-json` documentation and unit tests, and
`fava-publications-store-memory` documentation tests. A separate `--//:uniffi` Bazel build
passed for all three libraries. The two core inline test strata checked in context include
[progress wake and reentry](../../../crates/fava-publications/src/lib.rs#L1374-L1464) and
[store ordering](../../../crates/fava-publications/src/lib.rs#L2057-L2107),
[finished restore](../../../crates/fava-publications/src/lib.rs#L2399-L2445),
[live routing](../../../crates/fava-publications/src/lib.rs#L2510-L2593),
[retry and late reply](../../../crates/fava-publications/src/lib.rs#L2653-L2795), and
[stop during signing](../../../crates/fava-publications/src/lib.rs#L2797-L2845).
The JSON tests cover [recovery](../../../crates/publications-store/json/src/lib.rs#L103-L125)
and [terminal-file removal](../../../crates/publications-store/json/src/lib.rs#L127-L172).

Two additional bounded checks used the public `fava-publications` interface linked against the
Bazel-built libraries. Both used a single unsigned local draft, a scope with a local signer and
one exclusive relay URL, no delivery assembly, and a store whose `save` pushes a clone into a
mutex-protected vector. The first published once, recorded the same refusal twice, and stopped
twice. It asserted five saves and equality of the duplicate answer and stop pairs. The second
registered an event callback that marks its own entry, reads that earlier publication ID using a
second owner handle, and tries to mark its return. Publishing another intent from a new thread
reached callback entry, then the waiting main thread timed out after 250 ms with no return from
the read. The lock path explains the observed stall. No real relay contacted in either check.

The review compared the current spec's storage decision with the concrete adapter. It did not
reenact a filesystem interruption, measure large-receipt or many-relay throughput, run Swift
on a device, or recreate the mixed automatic/manual answer sequence. The Rust source shows
where those costs or inconsistencies can occur. The public design for how delivery ends when
all app handles are dropped was deliberately left open after explicit shutdown was removed
from the active direction. It stayed out of the verified findings.
[Shutdown decision history](../../../docs/specs/fava.md#L287-L310)
