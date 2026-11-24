# Terminal example ownership review

Reviewed at `c64ee034`. `fava-repl` makes ordinary fava2 operations available at a prompt or
in a script. The terminal owns input, the script language, variable lifetimes and presentation.
A binding should turn a script argument into a Rust argument, call the regular operation, and
show the result. Relay demand, publication, routing, event matching and protocol meanings still
belong to the same library crates that own them for any other app.
[Consumer requirement](../../../docs/specs/e2e-apps.md#L3440-L3448) ·
[Command and binding design](../../../docs/specs/e2e-apps.md#L3474-L3520)

## Findings from this pass

- [One traffic log can detach another log](../findings/terminal/traffic-logs-do-not-own-their-attachment.md)
- [Opening one traffic frame copies the whole log](../findings/terminal/one-traffic-row-copies-the-whole-history.md)
- [The feed card copies history it will not draw](../findings/terminal/feed-card-copies-hidden-events.md)
- [The live query card reads back its own JSON projection](../findings/terminal/query-card-reads-back-its-own-json.md)
- [Interactive startup builds the command registry twice](../findings/terminal/terminal-startup-builds-the-command-registry-twice.md)
- [Terminal bindings narrow two native counts](../findings/terminal/terminal-counts-have-a-smaller-range-than-rust.md)
- [Attaching a terminal widget also serializes its unused text result](../findings/terminal/attached-widgets-serialize-an-unused-result.md)
- [Help omits an available traffic-log field](../findings/terminal/help-omits-readable-traffic-history.md)
- [Four event-list paths repeat the same payload copy](../findings/terminal/event-list-bindings-repeat-deep-copies.md)

The first pass already covered success with zero destinations, subscription settings tracked
twice, the paused input loop and the outdated terminal example. Those observations are distinct
from the new ownership and repeated-work cases above.
[Earlier terminal findings](../../examples-and-proof/README.md#what-an-app-sees)

## Coverage denominator

All 80 tracked Rust files in the package are accounted for. The production table covers 63
files and **852 authored functions or methods**, including the build script. The other **322**
functions or methods are test cases, step code or test helpers. They span 17 test-only files,
18 inline test modules, and two individually gated helpers. Rust signature declarations count
as authored methods. Constructors registered through closures are reviewed in the surrounding
binding row. Macro-generated methods are reviewed
at the expansion's source contract and use sites. This is a source count, with no compiler
export or branch execution claim. [Repository source inventory](../inventory.md#rust-source-checklist) ·
[Binary root](../../../examples/fava-repl/src/main.rs#L1-L33) ·
[Binding root](../../../examples/fava-repl/modules/mod.rs#L14-L104)

## Session, language, and presentation

Each row accounts for the authored operations in its ranges. The roles column identifies
the state or decision reviewed and the normal caller or use.

| Source and operations | Role and boundary |
| --- | --- |
| [Binary entry](../../../examples/fava-repl/src/main.rs#L1-L33), 1 · [Launch and app contract](../../../examples/fava-repl/src/app.rs#L19-L209), 6 · [Session driver](../../../examples/fava-repl/src/run.rs#L15-L180), 8 | Start the resize handler, choose prompt versus input file or pipe, read and run init, then drive one evaluator. The session owns stop status and hook cleanup. Prompt and script reuse grammar and dispatch. Interactive startup constructs redundant binding metadata. |
| [Find a command](../../../examples/fava-repl/src/commands.rs#L10-L48), 1 · [Build the command list](../../../examples/fava-repl/build.rs#L1-L46), 2 | The build lists bundled files. The running session chooses a user's command file before the bundled command. One generator serves both builds. This is terminal command policy. |
| [Console representation and channels](../../../examples/fava-repl/src/console.rs#L18-L393), 30 · [Error wrapper](../../../examples/fava-repl/src/error.rs#L1-L24), 3 | Console owns input requests, output selection, time spent answering, and orderly stop. Prompt and password wait time belongs here. A plain-output server and a screen server are distinct destinations for the same messages. |
| [Grammar structure and entry points](../../../examples/fava-repl/src/syntax.rs#L1-L329), 18 · [Names, statements, and macros](../../../examples/fava-repl/src/syntax.rs#L330-L537), 11 · [Macro arguments and expression parsing](../../../examples/fava-repl/src/syntax.rs#L538-L690), 9 · [References, paths, and composite literals](../../../examples/fava-repl/src/syntax.rs#L691-L837), 9 · [Numbers, strings, and escapes](../../../examples/fava-repl/src/syntax.rs#L838-L957), 7 | Owns the REPL language, incomplete-input detection, and source spans. An unfinished check and full evaluation use the same parser. Text interpretation belongs here. Native domain types still enter through converters. |
| [Bindings and argument frame](../../../examples/fava-repl/src/engine.rs#L1-L229), 17 · [Deadline and evaluation state](../../../examples/fava-repl/src/engine.rs#L230-L354), 6 · [Evaluator setup and syntax dispatch](../../../examples/fava-repl/src/engine.rs#L355-L578), 7 · [Input, move, and invoke](../../../examples/fava-repl/src/engine.rs#L579-L742), 5 | Binding slots retain terminal variables and their move sites. Positionals temporarily expose argument values. A common invocation enforces script ownership and dispatches native operations. Deadline controls an app command and excludes actual waits for human input. |
| [Comparisons, wait, and macros](../../../examples/fava-repl/src/engine.rs#L743-L907), 7 · [Help, prompt, and automatic query result](../../../examples/fava-repl/src/engine.rs#L908-L1104), 8 | The REPL owns assertion equality and waits on ordinary change cursors. Help shares the method registry and discovers fields through the output projection, omitting ones read directly. Automatic query completion uses the same native cache read as explicit get and duplicates the terminal result conversion. |
| [Expression output and widget setup](../../../examples/fava-repl/src/engine.rs#L1105-L1299), 7 · [Screen instructions and command arguments](../../../examples/fava-repl/src/engine.rs#L1300-L1437), 3 · [Command runs and exit hooks](../../../examples/fava-repl/src/engine.rs#L1438-L1603), 6 · [Fields, rendering, and line dispatch](../../../examples/fava-repl/src/engine.rs#L1604-L1646), 4 | Runs shell commands when expressly invoked, settles values and presents widgets, shares native evaluation with packaged command bodies, and returns the command's last value. The command runner also serves exit hooks. An attached widget can discard text that the evaluator already generated. |
| [Binding metadata and method lookup](../../../examples/fava-repl/src/module.rs#L22-L415), 26 · [Binding registration and app mount](../../../examples/fava-repl/modules/mod.rs#L1-L138), 2 · [Completions](../../../examples/fava-repl/src/complete.rs#L1-L218), 5 | Registry indexes mounted names, available methods and widgets. Type metadata and actual argument conversions are separate. Existing tests compare declared signatures with terminal call metadata. The registry recreates the full definition set even for a full mount. |
| [Primitive argument conversions](../../../examples/fava-repl/src/convert.rs#L1-L141), 18 · [Native handles and optional values](../../../examples/fava-repl/src/convert.rs#L142-L252), 10 · [Filter literal setup and setters](../../../examples/fava-repl/src/convert.rs#L253-L333), 4 · [Mixed fixed, live and query fields](../../../examples/fava-repl/src/convert.rs#L334-L446), 8 · [Call-scoped diagnostics](../../../examples/fava-repl/src/convert.rs#L447-L529), 10 | Converts script values to native inputs and delegates field updates to `fava`. Bech32 decoding uses `fava-nip19`. The filter literal selects public setters for mixed live/static data. The matcher remains in the library. Count wrappers inconsistently choose widths. |
| [Native values and their projections](../../../examples/fava-repl/src/value.rs#L28-L610), 39 · [Query result adaptation](../../../examples/fava-repl/src/query.rs#L14-L277), 43 · [Collected event view](../../../examples/fava-repl/src/collect.rs#L13-L231), 19 · [Wait for one change source](../../../examples/fava-repl/src/wait.rs#L1-L33), 1 | Terminal values retain native handles and adapt callbacks. `fava` still owns query construction, composition, ordering of native query results, and stopping work. Subscription display collects app results because the script has no callbacks. The terminal separately repeats settings and copies shared event handles and payloads for display. |
| [Terminal mode and input thread](../../../examples/fava-repl/src/screen.rs#L61-L215), 8 · [Escape folding and live wakes](../../../examples/fava-repl/src/screen.rs#L216-L308), 3 · [Running widgets and focus](../../../examples/fava-repl/src/screen.rs#L309-L441), 9 · [Layout, summary and hint plan](../../../examples/fava-repl/src/screen.rs#L442-L587), 3 | Input and screen own raw mode, user events, widget change-following and layout. The single input thread keeps the terminal library's event reads on one thread. The existing paused-input finding concerns its waiting mechanism. |
| [Viewport and render lifecycle](../../../examples/fava-repl/src/screen.rs#L588-L791), 7 · [Widget updates and selection](../../../examples/fava-repl/src/screen.rs#L792-L1133), 16 · [Main screen event flow](../../../examples/fava-repl/src/screen.rs#L1134-L1255), 7 · [Paint and serve](../../../examples/fava-repl/src/screen.rs#L1256-L1333), 3 | Screen owns visible slots, the retained chip and action selection. Render, keyboard lookup and wake events call a widget's own behavior. Full feed copies come from the widget's implementation rather than a feed data decision made here. |
| [Editor](../../../examples/fava-repl/src/entry.rs#L62-L401), 22 · [Widget interface](../../../examples/fava-repl/src/widget.rs#L22-L259), 40 · [Text, JSON and card layout](../../../examples/fava-repl/src/render.rs#L8-L175), 11 · [Styled text references](../../../examples/fava-repl/src/styled_text.rs#L17-L98), 4 | The editor owns key handling, recall, password masking and submission. Widgets choose presentation while the screen selects and draws them. Plain results and terminal cards share detached styled text, and active references resolve only in the live presentation consumer. |

## Native bindings and app-owned views

The registration files include conversion and forwarding closures that run from the registry.
The library crates own the operations called through those closures.

| Source and operations | Role and boundary |
| --- | --- |
| [Assembly and fava bindings](../../../examples/fava-repl/modules/fava/mod.rs#L27-L799), 16 · [Terminal-only handle adapters](../../../examples/fava-repl/modules/objects.rs#L13-L94), 5 | Assemble native cache, publication store, relay pools and prepared routers named by the script. Adapt builder results, native calls and move-only router values. Session and router policy remains in the library. |
| [Subscription card](../../../examples/fava-repl/modules/fava/subscription_card.rs#L72-L456), 22 · [Value subscription card](../../../examples/fava-repl/modules/fava/value_subscription_card.rs#L49-L316), 18 · [Tag map](../../../examples/fava-repl/modules/fava/tag_map.rs#L35-L237), 17 | Own app summaries, status colors and what remains on screen on drop. Source states come from requests and native views. Terminal state gathering is legitimate for display. The value card makes a needless round trip through its own JSON. |
| [Primitive bindings](../../../examples/fava-repl/modules/primitives.rs#L10-L153), 9 · [Event-builder bindings](../../../examples/fava-repl/modules/fava_event_builder/mod.rs#L9-L196), 1 · [NIP-19 projections](../../../examples/fava-repl/modules/fava_nip19/mod.rs#L13-L240), 2 · [Local signer binding](../../../examples/fava-repl/modules/fava_signer_local/mod.rs#L11-L83), 1 · [Live snapshot binding](../../../examples/fava-repl/modules/live.rs#L7-L19), 1 | Call real public key, event, event builder, signing and encoding functions. Bind native record constructors, mapping functions and live snapshots explicitly. The terminal formats printable fields. Signing and wire encoding use the native implementations. |
| [General event cache](../../../examples/fava-repl/modules/fava_event_store.rs#L21-L50), 2 · [Memory backend](../../../examples/fava-repl/modules/fava_event_store_memory.rs#L15-L37), 1 · [SQLite backend](../../../examples/fava-repl/modules/fava_event_store_sqlite.rs#L14-L31), 1 · [Memory publication store](../../../examples/fava-repl/modules/fava_publications_store_memory.rs#L13-L25), 1 | Recognize the two offered backend types at the language boundary. Construct native storage. Event and publication persistence rules are delegated. |
| [Feed and source adaptation](../../../examples/fava-repl/modules/fava_feed/mod.rs#L24-L280), 22 · [Feed card](../../../examples/fava-repl/modules/fava_feed/feed_card.rs#L31-L194), 11 · [Held arrival view](../../../examples/fava-repl/modules/fava_feed/held.rs#L23-L62), 3 | Query, merge and paging use `fava-feed`. Holding new rows offscreen until reveal is terminal presentation. Its copy and the script's native-sized count conversion deserve changes. |
| [Follows bindings](../../../examples/fava-repl/modules/fava_follows/mod.rs#L16-L123), 6 · [Group binding setup and projections](../../../examples/fava-repl/modules/fava_simple_groups/mod.rs#L23-L215), 10 · [Group draft projection](../../../examples/fava-repl/modules/fava_simple_groups/drafts.rs#L16-L82), 6 · [Group list edits](../../../examples/fava-repl/modules/fava_simple_groups/lists.rs#L13-L124), 2 · [Group management](../../../examples/fava-repl/modules/fava_simple_groups/management.rs#L13-L270), 3 · [Group query binding](../../../examples/fava-repl/modules/fava_simple_groups/queries.rs#L18-L189), 11 | Use the crate-provided drafts, membership and management operations, typed list edits, and query builders. Leave signing, encryption, and route choice with their native owners. The terminal supplies script-shaped dictionaries and lists. |
| [Followed group card](../../../examples/fava-repl/modules/fava_simple_groups/group_list.rs#L33-L595), 30 | Converts multiple native rows into one group display with attributed people and request status. The grouping is the view's presentation choice. It delegates actual membership, discovery, and feed requests. |
| [Publications binding](../../../examples/fava-repl/modules/fava_publications/mod.rs#L11-L43), 1 · [Publication card and relay actions](../../../examples/fava-repl/modules/fava_publications/publication_card.rs#L28-L340), 15 | Reads native state and builds actions that call native stop or retry. The progress wording belongs to the terminal. The earlier zero-destination display problem remains a distinct presentation finding. |
| [Relay calls](../../../examples/fava-repl/modules/fava_relay/mod.rs#L17-L116), 1 · [Retained request and option wrappers](../../../examples/fava-repl/modules/fava_relay/requests.rs#L19-L105), 11 · [Relay pool calls and live views](../../../examples/fava-repl/modules/fava_relay_pools.rs#L18-L120), 4 · [Pool and relay cards](../../../examples/fava-repl/modules/fava_relay/relay_cards.rs#L36-L562), 30 | Calls the actual relay, pool, request and document operations. Counts displayed holders and connection states from native views. The library owns pooling and wire planning. |
| [Traffic capture and presentation](../../../examples/fava-repl/modules/fava_relay/traffic.rs#L37-L699), 32 | Owns history, search, viewport and callback-following. The receive formatter delegates frame decoding. Its small outbound preview reads the encoded shape because the transport observer supplies raw text. It falls back to raw when unknown. Attachment and teardown need an ownership contract. Single-entry inspection can use a direct lookup. |
| [App router binding](../../../examples/fava-repl/modules/fava_router_app.rs#L13-L27), 1 · [Fallback router binding](../../../examples/fava-repl/modules/fava_router_fallback.rs#L13-L24), 1 · [Outbox router binding](../../../examples/fava-repl/modules/fava_router_outbox/mod.rs#L13-L57), 1 · [Common relay list adapter and macro](../../../examples/fava-repl/modules/relay_list.rs#L1-L85), 1 | The terminal shares a list adapter across the library routers. The routers retain distinct routing decisions. Outbox's numeric binding narrows the native option. |
| [Transport object](../../../examples/fava-repl/modules/fava_transport_websocket.rs#L16-L28), 1 · [Network switch type](../../../examples/fava-repl/modules/network/mod.rs#L26-L97), 7 · [Offline transport decorator](../../../examples/fava-repl/modules/network/switch.rs#L15-L116), 11 · [Network card](../../../examples/fava-repl/modules/network/card.rs#L17-L103), 9 | The application intentionally simulates losing its network by decorating a normal transport. It owns the online flag, connections it opened, and display. Reconnect logic remains with `fava-relay`. |
| [Shared card drawing](../../../examples/fava-repl/modules/card.rs#L24-L234), 16 · [Presentation binding and card](../../../examples/fava-repl/modules/presentation/mod.rs#L21-L150), 16 | Common styles, rows and transcript text are presentation utilities. The explicit presentation type holds text and references, with no dependency on event or publication rules. |

## Launchers and test code

- The [Bazel file](../../../examples/fava-repl/BUILD.bazel) builds the binary from the engine and
  binding sources, packages command files as build data, and wraps it with the fixture
  executables. [Cargo manifest](../../../examples/fava-repl/Cargo.toml)
  declares the same build generator and script suite. Source selection includes test-only
  modules under `#[cfg(test)]`, and the standalone scripts build separately.
- The [normal launcher](../../../examples/fava-repl/launch.sh) resolves Bazel runfiles and
  executes the binary. The [fixture launcher](../../../examples/fava-repl/with-relay.sh) delegates
  profile setup, URL substitution, and process cleanup to the existing fixture supervisor.
  Bundled [commands](../../../examples/fava-repl/commands/README.md)
  and [init](../../../examples/fava-repl/init.fava) are consumers of the same ordinary bindings.
- The test-only files are the two harnesses and their [shared support](../../../examples/fava-repl/tests/support.rs),
  binding-local `tests/` directories, and the group [captured replay](../../../examples/fava-repl/modules/fava_simple_groups/replay.rs)
  selected only by the group's [test gate](../../../examples/fava-repl/modules/fava_simple_groups/mod.rs#L20-L21).
  The tape contains integration inputs and assertions. In mixed files, the inline test modules and two group-list test helpers
  sit outside the ranges recorded above.
- All **14** test targets passed in a fresh `tools/bazelw test //examples/fava-repl/...` run with
  cached test results disabled and repository downloads disabled. This covers unit, plain
  terminal, packaged command, and module scripts. Separate probes reproduced the stale traffic
  log detachment, the numeric binding restriction, and inconsistent field help. Other findings
  are based on inspected source. No live public-relay session, terminal redraw profile, or
  separate build through Cargo was run.
