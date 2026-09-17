## Context

See `proposal.md` for motivation and `specs/scoped-fava-defaults/spec.md` for
the behavioral contract.

Today `PublicationInput { event: EventInput, write_relays: WriteRelays }` is
the app-facing input, and `WriteRelays` has three variants:

```rust
pub enum WriteRelays {
    Routed,
    RoutedWith { on_relays: BTreeSet<RelayUrl>, exclusive_relays: Option<BTreeSet<RelayUrl>> },
    To(BTreeSet<RelayUrl>),
}
```

Five facts are known about it from reading the current code:

1. `FavaHandle::publish` (`crates/fava/src/lib.rs:329-357`) takes only
   `publication.event()` off the input and builds a fresh `PublicationInput`
   from the resolved scope. The caller's `write_relays` never reaches
   `Publications`.
2. `RoutedWith { exclusive_relays: Some(_) }` is unreachable *through the
   facade*: that branch needs `self.scope.routing()` true, and
   `ResolvedScope::apply` (`crates/fava-scope/src/lib.rs`) rejects
   `exclusive_relays.is_some() && routing`. It is not unreachable in general —
   `WriteRelays`, `WriteRelays::routed_with`, and `Publications::publish` are
   public (`crates/fava-publications/src/lib.rs:593,612,1254`, re-exported at
   `crates/fava/src/lib.rs:12`), so a library caller still builds it directly.
   The exclusive filters at `:1320-1334` and `:1730-1740` are therefore
   reachable public API, not dead code, and deleting the type is what closes
   the contradictory state.
3. The unrouted branch intersects `on_relays` with `exclusive_relays`
   (`crates/fava/src/lib.rs:346-349`). That behavior is live and specified
   (`openspec/specs/scoped-fava-defaults/spec.md:157-158` and its scenario at
   `:167-169`). It does not contradict the neighbouring "union" sentence at
   `:91-93`, which is conditioned on routing being enabled; it contradicts the
   decision that a caller-specified relay set stays fixed. Removing it is a
   deliberate behavior change, not a dead-code cleanup.
4. Inside `Publications`, the retained `write_relays` value is read in exactly
   five places after admission: `routed_description` (`:729`), `is_terminal`
   (`:742`), `all_destinations_accepted` (`:759`),
   `acquire_route_destinations` (`:1731`), and `Publication::route`
   (`:2094`). Every one of them asks a yes/no question: *is this publication
   routed?* It is also exposed by the accessor `write_relays()` (`:684`) and
   written by the wire encoder (`:2262`), both of which this change replaces.
   The relay sets themselves are used once, at admission (`:1319-1335`), to
   seed `destinations` — which is already retained and already persisted.
5. `destinations` is seeded once at admission (`:1351`) and thereafter only
   inserted into, only by `acquire_route_destinations` (`:1740`). Answers are
   gated on `destinations.contains` (`:1464`, `:1507`, `:1563`). So for
   unrouted work `destinations` equals the admitted set forever.

## Goals / Non-Goals

**Goals:**

- One relay vocabulary. Publication relay selection is `sources.relays`,
  `sources.on_relays`, `sources.routing`, resolved exactly like every other
  operation's and projected to the owner exactly like subscription's.
- Make the silent-drop defect unrepresentable rather than fixed.
- Keep caller-specified relay sets fixed and keep generic routing.
- Remove the stale exclusivity/publication contract and the code implementing
  it.
- Leave routing algorithms, send behavior, and read admission untouched.

**Non-Goals:**

- Reinstating relay policy inside `Publications`. It receives decided relay
  work and never resolves, merges, filters, or re-reads scope fields.
- A replacement enum, wrapper, alias, or `From` shim for `WriteRelays`.
- Changing `Scope` normalization, `ScopeError`, or `exclusive_relays` read
  admission.
- Persisted-store migration.

## Decisions

### 1. The retained destination model is one boolean

`PublicationState` loses `write_relays: WriteRelays` and gains
`routing: bool`, with accessor `routing()`. Nothing else is added.

```text
WriteRelays::Routed                                    -> routing: true,  destinations seeded {}
WriteRelays::RoutedWith { on_relays, exclusive: None } -> routing: true,  destinations seeded on_relays
WriteRelays::To(relays)                                -> routing: false, destinations seeded relays
WriteRelays::RoutedWith { exclusive: Some(_) }         -> deleted with no replacement
```

`Routed` and `RoutedWith { on_relays: {}, exclusive: None }` were already
behaviorally identical; collapsing them is a simplification, not a loss.

The seeded `on_relays` needs no separate retained field: at admission
`destinations == on_relays` in every case, and after admission only routed
publications grow the set (fact 5). The five post-admission readers become:

```rust
routed_description() -> self.routing.then(|| ...)
is_terminal()        -> !self.routing && (error or every destination answered)
all_destinations_accepted() -> !self.routing && !destinations.is_empty() && all Accepted
acquire_route_destinations() -> Err(ProgressError::NotRouted) when !self.routing
Publication::route() -> Some(..) only when self.routing
```

`is_terminal` and `all_destinations_accepted` are rewritten here because they
read the deleted field, but this change does not own the terminality
*contract* — that belongs to `observable-states`, and `stop-publishing` is
actively changing it. The delta therefore states only which destinations exist
and whether more can arrive, and says nothing about terminality. See "Risks /
Trade-offs".

`acquire_route_destinations` drops its exclusive-relay filter outright and
inserts every route-selected URL, which is what it already did for every case
the facade can produce.

One thing is genuinely lost and is accepted: today `RoutedWith` retains the
app-specified `on_relays` beside `destinations`, so `destinations − on_relays`
recovers which URLs the router chose. Under `routing: bool` that provenance is
gone. Nothing in the workspace reads it (`git grep -n 'write_relays' --
crates examples` shows no such subtraction), and the change that removed
router taxonomy from destination persistence moved the same way. If per-URL
provenance is wanted later it is a destination-record question, not a reason
to keep a write-policy enum.

Alternative considered and rejected: a `PublicationDestinations { on_relays,
routing }` *retained* struct. It re-states at rest what one boolean already
says, and gives a future reader a place to put write policy back into
persistence.

### 2. `PublicationInput` is deleted, not shrunk

With `write_relays` gone, `PublicationInput` would wrap `EventInput` and add
nothing. `EventInput` is already public, already has `Builder`/`Signed`, and
already exposes `kind()`, `tags()`, and `content()`. So `PublicationInput`
disappears and `EventInput` becomes the publication input, gaining
`From<EventBuilder>` and `From<Event>` (moved off `PublicationInput`, where
they hardcoded `WriteRelays::Routed`).

`PublicationState::input() -> &EventInput` is unchanged. No alias named
`PublicationInput` is left behind.

### 3. `PublishOptions` mirrors `SubscribeOptions`

The sibling owner at the same level already solves this exact problem.
`crates/fava-subscriptions/src/lib.rs:161-169` defines:

```rust
pub struct SubscribeOptions {
    pub relay_work: bool,
    pub on_relays: BTreeSet<RelayUrl>,
    pub routing: bool,
    pub include_history: bool,
    pub sources: Option<BTreeSet<Source>>,
    pub account: Option<PublicKey>,
}
```

and `FavaHandle::subscribe` (`crates/fava/src/lib.rs:388-399`) fills it
field-by-field from the resolved scope. Publication takes the same shape,
carrying only the fields publication uses:

```rust
// fava-publications
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PublishOptions {
    pub relay_work: bool,                 // Default: true
    pub on_relays: BTreeSet<RelayUrl>,    // Default: {}
    pub routing: bool,                    // Default: true
    pub account: Option<PublicKey>,       // Default: None
}

pub fn publish(
    &self,
    event: impl Into<EventInput>,
    options: PublishOptions,
) -> Result<Publication<P>, PublishError>;

// fava
impl<P: PublicationStore> FavaHandle<P> {
    pub fn publish(&self, event: impl Into<EventInput>) -> Result<Publication<P>, PublishError>;
}
```

`FavaHandle::publish` becomes a projection with no logic of its own,
symmetrical with `subscribe`:

```rust
PublishOptions {
    relay_work: self.scope.relays(),
    on_relays:  self.scope.on_relays().clone(),
    routing:    self.scope.routing(),
    account:    self.scope.account(),
}
```

`Publications` applies `relay_work` at admission — `relay_work: false` seeds no
destination and retains `routing: false` — so the "publishes nowhere" rule
lives in one place, the way `relay_work` already does for subscriptions.
`scope.exclusive_relays()` is read by `query`, `count`, `watch`, and
`subscribe`, and by `publish` never.

The derive list is `SubscribeOptions`' own —
`Clone, Debug, PartialEq, Eq, Hash` — not a reduced set. Every field type is
already `Hash` there (`bool`, `BTreeSet<RelayUrl>`, `Option<PublicKey>`), so
the mirror costs nothing, and two sibling options values that derive
differently would invite the reader to look for a difference that does not
exist. `Default` is additionally implemented, matching `SubscribeOptions`.

`publish_as` is deleted rather than kept beside `publish`: keeping both would
be two doors again, and the account now travels in the options like it does
for subscriptions.

Alternatives considered and rejected:

- `publish(event, account, on_relays, routing)`, four positional arguments. No
  new type, but bool-blind at `routing` and gratuitously unlike the sibling
  owner's call. Two owners taking the same decided relay work in two argument
  shapes is the duplication this change exists to remove.
- `publish(event, &ResolvedScope)`. Two arguments and literally the Scope
  vocabulary, but it hands `Publications` `cache` and `exclusive_relays` —
  fields it must ignore — and so puts the whole write-policy surface back
  within reach of publication persistence. `FavaHandle::subscribe` already
  declines to forward the resolved scope for the same reason.

### 4. Protocol crates contribute the event and the scope separately

`fava_simple_groups::apply` currently does two unrelated things and coerces the
second:

```rust
pub fn apply(group: &SimpleGroup, input: PublicationInput)
    -> Result<PublicationInput, ApplyGroupError>;   // h tag + WriteRelays::To(union)
```

It becomes:

```rust
pub fn apply(group: &SimpleGroup, event: EventBuilder) -> EventBuilder;
pub fn scope<'a>(groups: impl IntoIterator<Item = &'a SimpleGroup>) -> Scope;
```

`apply` keeps the `h`-tag dedup and becomes infallible:
`ApplyGroupError::SignedEvent` existed only because a `PublicationInput` could
hold a signed event (`crates/fava-simple-groups/src/lib.rs:765-767`), and
`EventBuilder` cannot. `scope` returns a `Scope` whose `sources.on_relays` is
the union of the groups' host relays; `Scope::normalized` then resolves
`routing` to false, which is the group contract — a group event belongs on its
host, not on outbox-selected relays.

`scope` takes the whole group set in one call deliberately. `Scope::merge`
composes `on_relays` as `inner.or(outer)` (`crates/fava-scope/src/lib.rs`), so
the inner value *replaces* rather than unites: per-group scopes would silently
drop all but the last group's host. Taking the set removes that trap instead of
documenting it.

`scope` over an empty group set yields empty `on_relays` with routing false,
which publishes nowhere. That is the honest reading of "the relays these zero
groups require", it matches `relay_work: false`, and the spec states it rather
than leaving it to be discovered.

`fava-simple-groups` already depends on `fava`, which re-exports `Scope` and
`Sources`, so no new dependency appears.

`examples/e2e/simple-groups` already hand-builds the group `Scope` at both call
sites — the one-group publish and the two-group union at `main.rs:547-562` —
and separately calls `apply`. After this change those hand-built `Scope`s
become `fava_simple_groups::scope([group])` and
`fava_simple_groups::scope([group_a, group_b])`, and `group_input` collapses
into the `apply` call.

### 5. Dead write-policy errors go with the type

- `PublishError::EmptyDestinations` is constructed nowhere in the workspace:
  `git grep -n 'EmptyDestinations' -- crates examples spikes experiments`
  returns only the declaration (`:2115`), the `Display` arm (`:2143`), the
  `source()` arm (`:2168`), and `examples/e2e/publication-progress/README.md:8`.
  It described a rule — "an explicit publication requires at least one relay"
  — that the spec now contradicts, because `relay_work: false` legitimately
  admits a publication with no destination. Delete the variant and fix the
  README, which documents it as real.
- `ProgressError::ExplicitDestinations` is named after `WriteRelays::To`.
  Rename to `NotRouted`, which is the condition actually tested.

### 6. The persisted record changes shape

`WirePublication.write_relays: WireRelays` is replaced by
`WirePublication.routing: bool`; the `WireRelays` enum is deleted.
`destinations` already persists the relay set, so nothing else moves.

`WireState` uses `deny_unknown_fields`, so a store written by an earlier build
fails to decode with a `StoreFailure` rather than loading silently wrong.
There is no migration: this is a pre-release format change and affected stores
are recreated. `docs/architecture/persistence.md:89` states terminality in
`WriteRelays::To` terms and is rewritten to the routed/unrouted distinction.

## Risks / Trade-offs

- **Collision: `unified-fava-event-observation` MODIFIES the requirement this
  change REMOVES.** Its
  `specs/scoped-fava-defaults/spec.md:3` keeps the intersection sentence and
  the "Publication destinations are constrained" scenario, and adds a
  pre-signature admission rule this change's replacement requirement does not
  carry. Whichever archives second silently wins. → The archive task requires
  checking the canonical requirement first: if that change has already landed,
  its pre-signature paragraphs and scenarios are carried into the re-added
  requirement before archiving; if it has not, its delta drops the intersection
  sentence and scenario and retargets the new requirement name. Neither change
  depends on the other to build or validate.
- **Collision: `stop-publishing` changes the terminality rule this change's
  implementation rewrites.** Its
  `specs/observable-states/spec.md` ADDS "A caller can stop a publication",
  which makes a *stopped routed* publication terminal — directly incompatible
  with a bare `!self.routing` guard in `is_terminal`, and with any spec
  sentence saying a routed publication is never terminal. That is why the
  delta here carries no terminality text. → The archive task requires reading
  the canonical `observable-states` requirements first: if `stop-publishing`
  archived, `is_terminal` must be `(!routing || stopped) && ...` rather than
  `!routing && ...`, and the tasks here must not reintroduce the simpler
  guard; if it has not archived, its own implementation must key on `routing`
  rather than on the deleted `WriteRelays::To`. Neither change depends on the
  other to build or validate.
- **Collision: `scoped-operations` also deletes `Publications::publish_as`**
  (`tasks.md:53`, `design.md:140`). → Whichever lands first does it; the task
  here is a no-op if the symbol is already gone. No other overlap: that change
  does not touch `WriteRelays` or `PublicationInput`.
- **The deleted intersection has no test, so removing it is invisible.** →
  Every in-repo `exclusive_relays` publication case derives `on_relays` from
  the same set, making the filter a no-op; the new differing-set scenario is
  added as coverage for the new rule rather than converted from an old one.
- **A caller relies on the discarded `WriteRelays` on a `PublicationInput`.** →
  It is already discarded by `FavaHandle::publish`; the only in-repo case,
  `fava_simple_groups::apply`, already has its destination supplied through
  `Scope` at both shipped call sites. The absence grep in the tasks must come
  back empty before the change is done.
- **`routing: bool` reads as policy rather than as a retained fact.** → It is
  retained exactly as admitted and never re-derived; the spec says so and the
  restart scenario covers it.
- **`fava_simple_groups::scope` is forgotten and a group event goes to the
  wrong relays.** → Unlike today, forgetting it is visible: the publication has
  no host destination and answers nothing, rather than appearing to carry one.
  The package test asserts the destination through the published state, not
  through an input value.

## Migration Plan

1. `fava-publications`: delete `WriteRelays` and `PublicationInput`, move the
   `From` impls to `EventInput`, add `PublishOptions`, add `routing` to
   `PublicationState`, rewrite the five readers, rewrite the wire codec,
   delete the two dead error cases.
2. `fava`: project the resolved scope into `PublishOptions`, drop the
   re-exports, update `Fava::publish` and the `owner_failed` test helper.
3. `fava-simple-groups`: split `apply`, add `scope`, delete `ApplyGroupError`.
4. Update every remaining caller and test, including the in-crate `#[cfg(test)]`
   modules, then the examples and their READMEs, then
   `docs/architecture/{API,publications,persistence,nip29,routing}.md` and the
   `fava`, `fava-scope`, `fava-publications`, and `fava-simple-groups` READMEs.
   `crates/fava-scope/src/lib.rs:56` and `crates/fava-scope/README.md:10` carry
   the removed exclusivity/publication contract in prose and must be corrected
   with it.
5. Run the workspace build, tests, and the absence greps.

Rollback is a source revert plus recreating any publication store written in
the new format.
