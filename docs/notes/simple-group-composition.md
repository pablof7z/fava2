# Reactive simple-group composition

Owning contract and acceptance checklist, 2026-11-09. Native query, dynamic-feed and protocol
APIs below are implemented in the composition branch; integration validation continues until
the full checklist is proven. The baseline is `27e1bb70`; handle-owned `content_subscribe`
subsequently landed as `472323bd`.

## Outcome and authority

> oh, in the readme and in a showcase I want something like "list of groups {bookmarked,admined} by follows of current pubkey" as well as a "feed of groups {bookmarked,admined,membered} of follows of current pubkey" and demonstrate with real pubkeys (like _@f7z.io and _@fiatjaf.com's pubkeys) that should have people they follow with groups they have bookmarked, are admin of, and/or members of. the DSL to make this happen should be relatively good, so let's make sure we have a proper good primitives to express this composition in a nice way

> implement it all

2026-11-09, current Codex conversation; exact session identifier and UTC message times
unavailable. The second authorizes execution of the composed workflow. Names in the earlier
brainstorm are illustrative. This request authorizes its complete cross-crate README example.

The list uses bookmarked OR admined; the feed uses bookmarked OR admined OR membered.
Both follow the current account's live follows. A relationship is `(PublicKey, SimpleGroup)`:
the person and immutable group handle remain available throughout composition. Metadata enriches
that row with an optional value; unknown metadata does not remove the relationship.

> to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those

2026-11-09 15:39 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`.

## Owning design

### Generic lazy queries: fava

Extend the existing `LiveQuery`, rather than introducing a group query runtime:

| Operation | Contract |
| --- | --- |
| `union(other)` | Same-value set union, deduplicated by value; both inputs remain live. |
| `flat_map(mapper)` | Lazy value-to-values projection, distinct from the existing event-to-values builder operation. Many inputs may contribute one output. |
| `intersect_by(keys, key)` | Keyed semijoin: retain receiver rows whose key is currently in the key query. Either input independently changes the result. |
| `bind_first(child, project)` | Lazy left enrichment per input value. `child: Fn(&V) -> SortedQuery<W>` describes an ordered native child; `project: Fn(&V, Option<&W>) -> O` produces the enriched row from its first result or `None`. Retain unchanged children, start added children, stop and release removed children. |
| `subscriptions(factory)` | A lazy, keyed description of native `SubscribeBuilder` children for another owner to consume. It owns no feed head/page loop. |

These are methods on generic query descriptions, not new methods on `Fava` for groups.
Each operation participates in existing query identity sharing and whole-value/current gating.
Query membership and supporting event facts change together; changes to facts alone still
update sorted reads without rerunning a pure mapper for unchanged values.

`bind_first` starts upstream discovery in its parent operation context. An exclusive relay setting on
a child applies to that child, not to its captured upstream queries. Reuse covers **every
already-bound ancestor query identity**, including a captured `people` query after intermediate
projections to group keys. A query with explicitly different settings has its own native identity.
This is lexical reuse of an operation's dependencies, not a new router or mutable relay setting.
Independent root operations and explicit-setting sibling namespaces remain isolated. There is
no global query-ID-to-first-scope table; visiting union branches in a different order cannot
change which scope supplies a captured dependency.

Stopping or closing a started graph applies to existing and future children. Native holder
sharing controls actual wire REQ release. The live `ValueSubscription::requests()` view must
include additions and removals after the view was obtained; it must not capture a static list.
Keeping derived live results keeps their graph alive; releasing the final holder releases it.
Removed children do not mutate cached events or publication plans.

### Event facts: fava-observations and fava

The existing event-to-values fold in `fava-observations` already records selected event IDs,
timestamps and decoded values. Expose the minimal per-value event witnesses needed by `fava`;
do not duplicate events or invent another event store. A witness is event ID plus `created_at`.
`fava` carries these facts through query composition and derives native `Seen` from distinct IDs:

- Projection unions witnesses of all inputs yielding the output value.
- Union unions witnesses of both paths.
- Keyed semijoin preserves the retained receiver row's witnesses; matching-key events are
  selection dependencies, not additional events naming the row.
- Left enrichment combines the outer row's and selected child's witnesses. The same event counts once
  across either path. A missing optional child leaves the outer witnesses intact.

The optional projection occurs inside left enrichment. It does not create a standalone
witnessless `LiveQuery<Option<W>>`: the outer relationship event supports the row when metadata
is absent. The existing public sorted `(V, Seen)` result stays unchanged. No fake timestamps,
counts or silently empty sorted results are introduced for derived relationship rows.

One event yielding X and Y, both projected to Z, counts once for Z. Overlapping union paths
selecting the same event likewise count it once. Replacement/removal removes only that event's
contribution. These operations interpret no Nostr replacement or relay provenance themselves.

### Dynamic sources: fava-feed

`fava` provides a lazy `SubscriptionSet<K>` description from a key query and native builder
factory. Its start bridge gives `fava-feed` the native live key subscription and a factory that
retains the parent query context. It does not run subscriptions on behalf of the feed.
`Feed::new` consumes either its existing fixed builders or that description. No app-side watcher
or protocol-specific subscriber manager is introduced.

`fava-feed` owns one keyed source registry and all of its heads and pages. On key additions it
opens the ordinary builder; unchanged keys retain their source and paging progress. On removal
it stops that source's heads and pages and removes its event holders. A row remains selected
while another source/page still holds it. Existing `events()`, changes, relay paging/status and
boundary views must react to source membership changes, including views obtained before a new
source appears. Final-handle lifetime includes upstream discovery and all current children.

The registry's key is the immutable `SimpleGroup` after generic projection of relationship rows.
Two people naming the same handle share its source; removing one person keeps it while another
still contributes. Events appearing through different handles still merge once by event ID.
The attributed relationship selection remains available beside the feed; an event is not
given an invented author, membership, relation label or altered wire tags.

Explicit relays of every handle and child operation are fixed. New discovered handles add
whole fixed-relay operations. This does not add live relay configuration to a handle.

### Protocol meaning: fava-simple-groups

Use the native `LiveQuery<(PublicKey, SimpleGroup)>` for all three selectors. Keep the existing
saved-group selector instead of adding an alias solely for the example. Kind 10009 supplies the
saver, group ID and explicit host from its public rows. Private rows remain available through
the existing explicit decrypt/list API; this public-follow workflow does not decrypt others' lists.

Add admin/member selectors over an explicit fixed corpus of enforcing group hosts. For each
host, read kind 39001 or 39002 there with `#p` pushed down via
`Filter::new().kinds(kind).pubkeys(people)`, decode `(person, SimpleGroup(d, [host]))`, then apply
the generic keyed semijoin `.intersect_by(people, |(person, _)| *person)` so `people` stays bound
in the outer discovery context and unrelated `p` entries in multi-member roster events stay
excluded. The matching person is in a `p` row, not the state event's author.

This searches the supplied hosts only. NIP-29 does not provide a worldwide reverse membership
index. Neither a relay-signing key nor an indexer's seen-on URL identifies an enforcing host.
Do not route these queries to tagged people's NIP-65 read relays. Each state's current positive
rows are evidence; no absent row proves a global negative. Existing generic replacement remains
unchanged, and the deferred per-relay-version proposal stays deferred.

An extension on the attributed native query provides metadata enrichment and content source
descriptions. Metadata uses ordinary kind-39000 plus `d` queries, native `By::Newest`, and the
generic left enrichment's optional-first projection. It performs no local ranking or history retention. The existing
single-handle eager `metadata` helper remains the direct API; composition uses the same native
query construction lazily so parent operation settings are not lost through an eager start.

Content descriptions use `group.content_subscribe` with a fresh filter per handle. The caller
supplies content constraints and any limit. Keep group ID and host correlated: red on A and blue
on B must never become a flat `{red,blue}` × `{A,B}` union. Remove superseded `events_in` rather
than keeping a parallel compatibility workflow after all callers migrate.

## Consumer shape

The implemented selector and extension methods compose as follows:

```rust
let people = fava.follows(fava.current_pubkey());
let bookmarked = fava_simple_groups::simple_groups_saved_by(&fava, people.clone());
let admined = fava_simple_groups::simple_groups_admined_by(
    &fava, people.clone(), group_hosts.clone(),
);
let membered = fava_simple_groups::simple_groups_membered_by(&fava, people, group_hosts);

let groups = bookmarked.clone().union(admined.clone());
let list = groups.with_metadata(&fava).start();
let related = bookmarked.union(admined).union(membered);
let feed = Feed::new(related.content_subscriptions(&fava,
    |filter| filter.kinds(9).limit(50)));

for (person, group, metadata) in list.live().snapshot().iter() {
    println!("{person}: {} {metadata:?}", group.id());
}
for event in feed.events().snapshot().iter() {
    println!("{}", event.content);
}
```

The excerpt shows the complete requested cross-crate composition. Builder/session/routing
settings remain ordinary native operations. Discovery of follows and 10009 lists uses its own
configured normal relay context; metadata/content children use their explicit group hosts.

## Current relay admission

The `27e1bb70` product admits confirmed relay sources **or active publication intended relays**
in ordinary exclusive-relay reads. A pending own group post can appear immediately while offline.
Intended destinations are not confirmed `EventWithRelays.relays`. Composition delegates this
unchanged to `fava-publications`, the in-memory shared cache projection, `fava-events` and
`fava-observations`; it adds no accepted-only gate. Removing a group source releases its readers,
not cached events, intended destinations or publication plans.

## Delivery slices and acceptance

1. **Native generic query slice:** implement value projection, union, semijoin, ordered-child
   left enrichment, event-witness folding, lexical dependency reuse, dynamic requests and
   graph lifetime. Own `crates/fava` and the minimal mapped-facts interface in
   `crates/fava-observations`. No NIP-29 knowledge enters these crates.
2. **Feed slice:** consume native dynamic descriptions; own registry, heads/pages and all live
   views in `crates/fava-feed`. Preserve fixed-source behavior and existing cursor semantics.
3. **Protocol slice:** attributed selectors and query extensions in `crates/fava-simple-groups`;
   migrate content callers to handle-owned subscription and remove the superseded batch path.
4. **Consumer slice:** actual API bindings, consumer README and showcases. Current parallel REPL
   ownership covers `examples/fava-repl/modules/fava_simple_groups`, `modules/mod.rs`, manifests,
   `src/convert.rs`, `src/collect.rs` and new showcases; coordinate before touching those files
   or `Cargo.lock`. Do not add a follows runtime dependency merely to quote it in the README.

Acceptance is requirement-oriented:

- [x] The full list/feed expressions run without app-side subscriber orchestration, snapshots,
  waits or protocol runtime wrappers.
- [x] Bookmarked-only and admin-only groups both enter the list; bookmarked-only, admin-only and
  member-only groups all enter the feed. Overlap deduplicates, rather than requiring all relations.
- [x] Attribution retains each matching person and handle; unknown metadata retains the row.
- [x] A state event containing `p=[X,Y,Z]` remains selected while follows switch X to Y: X leaves,
  Y enters and unrelated Z never enters, without requiring an event-membership delta.
- [x] Account/follows/list/state changes update live children. Shared dependencies issue one
  native demand per operation; a group child cannot re-scope ancestor discovery.
- [x] Captured people queries through projected group keys preserve discovery context when
  union branch order is reversed. Independently started roots and explicit-setting sibling
  namespaces use their own scopes and never reuse the first root or branch's binding.
- [x] A newly discovered host in a bookmark creates its fixed-relay child from a cold empty
  graph. Admin/member discovery remains limited to the supplied host corpus.
- [x] Red/A and blue/B routing stays correlated; removal closes obsolete heads/pages, one
  remaining contributor retains a source, and final release closes all held native demand.
- [x] Existing `ValueSubscription::requests()` and feed event/relay/paging/boundary views see
  later additions/removals. Global stop/close includes future children. Removal leaves
  publication/cache facts unchanged.
- [x] Same-event multi-path projections/unions report exact distinct-event `Seen`; witness-only
  changes update ordering without changing membership or rerunning unchanged-value mappers.
- [x] Metadata t200 followed by late t100 remains t200; t300 wins through generic selection.
  Missing metadata is `None`; per-relay version history is not introduced.
- [x] Intended own posts appear offline; confirmed provenance is not fabricated. Clearing an
  intention and later confirmation follow the existing shared admission rule.
- [x] Real read-only showcases offer `_@f7z.io` and `_@fiatjaf.com`, show live traffic and typed
  list/feed output, and use authentic public contact/list/state events. Deterministic OR and
  mutation tests use owned signed fixture identities, not events forged for real users.

## Verified delivery

The implementation and its followups are merged into `master`. The combined canonical run
passed 17 test targets: the `fava`, `fava-observations`, `fava-feed` and `fava-simple-groups`
owner tests/documentation, scoped SDK/EOSE/list-change integration tests, and the REPL unit
and script targets. This includes 71 `fava` tests, 48 `fava-feed` tests, 22 simple-group tests,
13 management BDD scenarios, 137 REPL unit tests and 14 REPL script scenarios.

The owner formatting/strict Clippy checks and REPL strict Clippy checks passed. Ten new Rust
README example blocks also typechecked in an external harness; no harness setup was added to
consumer READMEs. Unrelated existing formatting in the REPL's `src/app.rs` and `src/syntax.rs`
was left unchanged.

Both exact remote commands in the [followed-groups showcase](../../examples/fava-repl/showcase/simple-groups-followed/README.md)
were run successfully again from canonical `master`, as was its deterministic replay command.
An interactive run additionally showed later metadata enrichment and newly arriving groups in
the same live views. The current-account fallback has a separate evaluator proof covering
unlogged state, login, logout and switching accounts without publishing events. Recorded remote
results are observations, not fixed expected network counts.

The captured public chains include fiatjaf → Setto → Mix Tape at `wss://basspistol.org` and
f7z → fiatjaf → `oycleloughr` at `wss://pyramid.fiatjaf.com`. These overlap all three relations;
they demonstrate actual data but cannot alone prove OR. Original signed events must retain
their host URLs: deterministic replay uses keyed `fava-transport-mock`, while real WebSocket
showcases read the actual hosts. Do not claim a relay enforces NIP-29 policy from a generic mock
or label captured replay as live network traffic.
