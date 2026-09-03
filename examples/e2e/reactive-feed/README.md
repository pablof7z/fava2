# Observing: one declarative query, reactive inputs

The app wants "all chat messages of all groups the people I follow have in their 1009" (3851) on
screen. It opens the feed once, synchronously, paints whatever is already known, and then does
nothing but re-render: when the logged-in account changes, or that account's follow list changes,
the *same* open query rerooots itself and pushes a newer complete snapshot. There is no second
`observe`, no array of queries, no `.limit()`, and no dialling on the open path.

## The API

```rust
let mut feed = fava.observe(query)?;                   // opens now; dials nothing
render(feed.current());
while let Ok(snapshot) = feed.changed().await {
    render(snapshot);
}

// One final declarative Query. No limit, ever.
Query::events()
    .kinds([Kind::from(9_u16)])?
    .authors(follows)                                  // ValueSet<PublicKey>, live
    .tag_values('h', groups)                           // ValueSet<String>, live
    .from_relays(["wss://a", "wss://b"])?;

Query::events().tag_values('h', ["photos", "work"]);
query.intersect_tag_values('h', ["photos"]);           // narrows, never broadens

// Reactive inputs compose as sets.
a.union(b);
a.intersection(b);
a.difference(b);

// The root of everything account-shaped.
$current.pubkey                                        // reactive current account
fava.with_account(bob).observe(query)?;                // same query, bob's account

// Protocol crates hand back plain Query values and pure decoders.
fava.observe(follow_list([alice]))?;
fava.observe(followers_of(alice))?;
let list = FollowList::from_event(&record.event)?;
list.author();
list.follows();                                        // Follow { pubkey, relay, petname }

// A snapshot is events plus per-relay occurrences.
for record in &snapshot.events {
    record.event();
    record.relay_occurrences();
}

// Bounded wait, for scripts rather than for UIs.
observation.wait_until(OPERATION_TIMEOUT, |snap| snap.events.len() >= n);
```

## Why it looks like this

Opening is synchronous. 21565: "Desired DSL opens synchronously: `fava.observe(query)?`; only
`changed().await` waits. Remove every stale `.observe(...).await?` and unnecessary `async fn`
introduced solely for opening." Every `.observe(...).await?` later in the dump is agent-written.
The reason is 18195: "if the relay is not online, it blocks the app."

One query, not a feed of queries. He proposed the array himself at 3783 (`feed = [ Query....from_relays([relay1]), Query.....from_relays([relay2])]`) and reversed it at 21532: "do not invent
reactive methods or an array-of-queries DSL. The established intended model is [...] one final
declarative `Query`, reactive `ValueSet<T>` inputs, nested protocol combinators, and set
composition (`union`/`intersection`/`difference`)." The account root is reactive too — 3905: "use
a reactive $current pubkey in your example."

No limit. 3911: "and remove all these fucking .limit() bullshit"; 25482: "huh?! requires a
limit?! why?!"; 25500: "no, no hash out -- this is outright WRONG -- remove it."

Names: 12594 — "didn't we say we were going to call things FollowList and that `Evidence` was
completley banned as a name anywher?" The per-relay facts are `relay_occurrences`.

What the read path underneath must honour, 45061, in his words: two identical REQs arriving inside
the debounce "would be joined and execute as a single subscription", later identical demand
attaches to the live one, and a running subscription is never rewritten.

## Open

- **Snapshot to `ValueSet` is unnamed.** He killed `follows_of(snapshot)` as a pure projection and
  said the replacement "must be live `Query` + `ValueSet<PublicKey>` composition" (6339) — but no
  call in the dump turns an open observation into that live set. `main.rs` leaves the two holes
  visible. This is the first thing the rewrite has to name.
- **`record.event()` or `record.event`.** 6610 records a "`record.event()` state accessor"; every
  worked example in the dump reads the field (`FollowList::from_event(&record.event)?`).
- **No completion signal.** Nothing public says "this query is complete." `wait_until` exists only
  as repl/harness machinery (52381) and as an agent's proposal (34512); he never asked for it.
  Grep for a public EOSE/complete door returns nothing.
- **Whether `Authority` filters reads at all.** 55566 starts from deleting it outright; he never
  confirmed, and at 48833 called the only case it serves "sooooooo rare that I don't care."
- **Thin, do not build on:** `only_from_relays` and any freshness/max-age input appear only in
  symbol inventories and one review brief (19781, 29936, 35413). No user statement wants them.
