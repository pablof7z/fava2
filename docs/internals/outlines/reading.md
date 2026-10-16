# Reading: queries and subscriptions — section plan

Plans `docs/internals/reading.md`. For each section: what it teaches, and the illustrations it
uses. Source/authority notes live separately, outside the repository.

**Teaches:** how `query`, `count`, `watch` and `subscribe` all read one combined selection; what a
scope's fields do to that read; how a request's live filters and a relay's REQ sharing keep one
subscription's demand current; what a subscription reports while open and what keeps it alive.
**Depth:** the four read operations, scope-driven demand and admission, request/filter mechanics,
routing and REQ union at the relay, progress reporting, retention and release.
**Not covered:** ground [the architecture overview](../architecture-overview.md) and
[offline-first](../offline-first.md) already teach (the owners, the event-level relay-fact
vocabulary, `Live` itself, cache-off/offline behavior) — referenced, not repeated. A relay's own
wire framing and REQ-combining mechanics belong to the relay crate, described here only as what a
subscription's demand looks like from outside it. Status beyond the final section.

**Opening.** Four calls, one path: `query` and `count` take fixed filters and return once;
`watch` and `subscribe` take a retained `Request` and stay open; `subscribe` is the only one that
may ask a relay, and only when the scope allows it. All four read the same combined selection, so
nothing a reader sees depends on which of the four opened it — only on what it asked for and how
long it stays open.

---

## 1. One level, four operations

Teaches Events as the one combined selection every read opens: direct retained records, the
optional cache, and whatever other read-only sources exist, reduced once by replacement, deletion,
expiry and limits. A retained publication already reached that selection through Fava's one
ordered drain before a read ever opens, so a subscription is not a second place that merges
publications in — it reads the same level a `query` does, with relay work added on top for
`subscribe`.

- Operation table: `query`/`count`/`watch`/`subscribe` — takes fixed filters or a `Request`, relay
  work, lifetime.
- Trace: `subscribe` registers and takes its first cache snapshot and direct records under one
  gate, so nothing admitted between those two steps is lost, then streams further changes.

## 2. A request and its live filters

Teaches `Request` as a set of filters plus NIP-19 event references, and `LiveFilter` as a filter
whose `ids`/`authors`/`kinds`/tag fields may each be a live set unioned with the filter's own
values; an empty live set matches nothing and opens no REQ; relay sets are never live, so reading
over different relays means opening a new read.

- Real sample: `fava.scoped(..).subscribe(LiveFilter::from(Filter::new().kind(Kind::Reaction)).authors(following))`
  where `following` is `fava_follows::follows(&fava, ..)` — a follow added or removed changes the
  subscription's matches and its relay demand without the app re-issuing anything.
- Note: the current account is one more live input; a read built on it follows account switches.

## 3. Scope: what a read asks for and what it accepts

Teaches the scope fields that shape a read specifically: `relays: false` (what `watch` is) opens
no REQ and consults no router, yet still receives whatever other open reads bring in; an
`exclusive_relays` set is the entire network demand and, unioned with `on_relays`, the only
provenance or retained-intent a read admits; without it, admission is unrestricted and `on_relays`
only adds demand.

- Field-to-read-behavior table: `relays`, `on_relays`, `exclusive_relays`, `cache` — each as what
  it changes about *this* read's demand and admission (cache-off's own four empty-result cases are
  offline-first's table, referenced here, not repeated).
- Worked pair: the same new event reaching a plain `subscribe` and an `exclusive_relays`
  `subscribe` on a different relay set — one admits it, the other does not, from the same arrival.

## 4. Routing and REQ sharing

Teaches a `subscribe`'s relay work as one route per request, turned into one REQ per (relay,
filter) the route wants; a changed request re-routes, holding every REQ it still wants before
releasing what it no longer does; while unchanged, the route only grows as destinations stream in.
Separately, independent subscriptions' REQs on one relay combine before anything is sent: an equal
or single-field-different filter joins a pending one by union, and a new REQ that a sent one
already covers is never sent at all — it references the covering REQ instead.

- Routing-pass sketch, read as what it means for one subscription's demand (the general routing
  mechanism is the architecture overview's §6).
- REQ-sharing worked example: a subscription opens `kinds:[0], authors:[alice,carol]` on a relay;
  a second subscription's `kinds:[0], authors:[alice]` on the same relay references the first
  instead of sending its own REQ, and releases only its own reference when it closes.
- Table: request change vs. REQ lifetime — new request, changed request, held-but-unwanted
  release, a written REQ never rewritten.

## 5. What a subscription reports

Teaches the two ways to read one: `next()`, a stream of items (a record entering or changing, an
id leaving, a relay added or removed with its filters, a relay's EOSE, a relay's CLOSE message),
and `live()`, a current `Results` snapshot with the same per-relay status and an aggregate `eose`
flag. The aggregate flag reports what the routed relays have said so far; it never gates, closes or
completes the read, which keeps receiving matching records before, at and after it reads true.

- Item table and `Results`/per-relay `RelayReply` field table (status, eosed, closed message,
  invalid-event count).
- Short trace: a publication's record gains a relay as its source after that relay's `eose` has
  already read true for the subscription — the aggregate flag describes relay replies, not
  delivery order.

## 6. Sharing, retention and release

Teaches two reads with equal inputs sharing one core — one route, one relay demand, one results
map — while each has its own reader queue, isolated from the others and from new arrivals; and
what specifically keeps that shared work alive: holding the `Subscription`, its records view, or
its outer demands observation retains the whole thing, while a cloned per-relay progress handle on
its own retains only that one REQ. The final drop of every such handle releases the route and REQ
handles at once, with no timer.

- Table: handle kind (`Subscription` / records view / outer demands observation / a cloned
  per-relay progress handle) against what it keeps alive.
- Note: this ownership is specific to a subscription's retained work, not a general rule that
  every `Live` view retains its producer — the architecture overview's §4 covers the general case.

## 7. Implementation status

Teaches the difference between settled-but-unbuilt and undecided for reading, in two short lists.
Settled but not yet built: one scope reaching the live inputs a request is built from, rather than
each helper opening its own under shared defaults. Undecided: the internal name replacing `Core`,
and whether a runtime, non-persisted explanation of why a relay was chosen is worth building.
