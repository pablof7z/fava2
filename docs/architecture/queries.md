# Queries

`fava-queries` owns the one public query language used by applications,
protocol packages, subscriptions, and routers.

## Description contract

`Query<T>` is inert. Constructing or cloning it performs no I/O, reads no
owner, and starts no task. A clone retains the same description and callback
identity; a separately constructed callback is a different description.

Event leaves preserve complete native `nostr::Filter` values, including fields
that an executor cannot currently run. Source choice is captured per leaf:

```rust
let routed = Query::events([filter]);
let inclusive = Query::from([filter], [relay]);
let qualified = Query::only_from([filter], [relay]);
```

`events` uses normal routing. `from` acquires from exactly the named relays but
allows any locally accepted match. `only_from` uses the same exact acquisition
set and requires an Events-owned occurrence at one of those relays. Nested
leaves keep their own source choices.

## Typed inputs and transformations

`Query::fixed(value)` captures one caller-supplied value. `Query::live(live)`
reads and observes the retained shared value only while ordinary subscription
execution retains the query. Its value, revision, and closure fact come from
one coherent captured level. `filter_map` has zero-or-one output per input and
`flat_map` has zero-or-many:

```rust
fn filter_map<U>(self, f: impl Fn(&T) -> Option<U> + Send + Sync + 'static)
    -> Query<U>;
fn flat_map<U, I>(self, f: impl Fn(&T) -> I + Send + Sync + 'static)
    -> Query<U>
where I: IntoIterator<Item = U>;
```

Outputs need not implement `Clone`, equality, ordering, or serialization.
Every transformed value retains the associations of the values that produced
it. `query_map` evaluates an independently sourced nested query for each input.
`collect_map` assembles protocol state from one branch's complete current value
set without schema or runtime registration.

`Query::union` concatenates compatible typed branches. Event-leaf `authors`
evaluates all author-producing branches, unions and deduplicates their public
keys, and intersects them with any native author constraint already present.
An absent or empty dynamic branch contributes no match; it never removes the
author axis and never opens an unrestricted read.

```rust
let follows = Query::only_from(
    [Filter::new().kind(Kind::ContactList).author(viewer)],
    [relay.clone()],
).flat_map(|event| valid_p_tags(event));

let notes = Query::only_from(
    [Filter::new().kind(Kind::TextNote)],
    [relay],
).authors([Query::fixed(direct), follows]);
```

The direct branch starts no follows lookup. Replacing the current kind-3 winner
reevaluates the same retained note query: removed authors retract, new authors
enter, and fixed authors remain.

## Accepted results

`QueryResult<T>` is an immutable accepted-value view. `values()` and `iter()`
yield `QueryValue<T>` entries backed by shared `Arc<T>` values. A query value
exposes `value()`, `value_arc()`, and `associations()`. Accepted-event
associations retain the Events-owned `EventRecord`, including its factual relay
occurrences; fixed, live, and relay-document inputs use their own association
kinds.

`sources()` returns factual `SourceRecord` values. Each record keeps source
kind, input or attempt revision, initial-response history, later interruption,
failure, and closure as separate facts. Therefore these remain distinct:

- unfinished relay input;
- processed EOSE success, including successful empty response;
- relay refusal or local acceptance failure;
- a disconnect after a previously processed EOSE;
- store or relay-document failure;
- unsupported native execution such as `search`.

Pending publications are deliberately absent from `QueryResult<T>`.

## Relay documents and protocols

`Query::relay_document(relay)` uses the Relays owner's retained public document
operation. `authored_by_relay_document(relay)` admits accepted events only when
their author equals that document's usable NIP-11 `self` key, preserving both
event and document associations. Simple-groups composes this with per-group
`OnlyFrom` leaves and typed callbacks; it registers no schema, template, reader,
or protocol executor.

## Deferred decisions

This language publishes no `Scope` type or defaults. It does not choose a final
mixed pending-result container, pending source policy, or session model. Those
decisions are outside this change.
