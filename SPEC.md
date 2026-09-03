# What an app can do

This describes fava from the outside: what someone building an app asks for, what they get
back, and what they see change. Nothing here says how any of it works inside.

It is deliberately incomplete. It is the starting point.

Rust appears in places to make a shape concrete. It is illustrative only — names, types and
spellings are not settled by anything written here.

---

## Starting up

An app builds one fava, once, and keeps it for as long as it runs.

There are three decisions, and no others: where things are kept, which relays to begin with,
and which routers decide where things go. All three have defaults worth having.

"Where things are kept" is not one place. Events fava has seen, and signed events that have
not yet reached every relay, are different problems with different answers — one is a cache
that can be thrown away, the other is work that must survive a crash. They are chosen
separately.

```
the app starts fava with nowhere to keep anything
    -> what it learns lasts as long as the process
    -> enough for a script, a test, a one-shot tool

the app starts fava with a place on disk
    -> what it learned is still there next time
    -> so is any signed event that had not yet reached every relay
```

Nothing about protocols is said at startup. An app that wants to follow someone, or post into
a group, says so at the moment it does it — never as configuration.

Starting up touches no network. Connections happen when something needs one.

```rust
// An app that keeps nothing.
let fava = Fava::in_memory();

// Each store is its own crate, and each is chosen on its own.
let fava = Fava::new()
    .events(fava_events_redb::at(dir.join("events"))?)   // seen events; droppable
    .pending(fava_pending_redb::at(dir.join("pending"))?); // signed, not yet delivered

// Mixing is normal: keep the work, throw away the cache.
let fava = Fava::new()
    .events(fava_events_memory::new())
    .pending(fava_pending_redb::at(dir.join("pending"))?);

// A convenience for the obvious layout, not the only way to say it.
let fava = Fava::at("~/.local/share/myapp")?;

// Logging in is a separate act. It can happen later, or never.
fava.log_in(signer)?;
```

### What this assumes

- One fava per app, held for the life of the process. It is not built per request.
- The app either has somewhere to put files, or deliberately has nowhere.
- Storing seen events and storing undelivered work are different jobs. An app may reasonably
  want one in memory and the other on disk.
- Signing happens outside. Fava is handed something that can sign; it does not generate,
  store, or manage keys.
- The relays an app names at startup are a small, known set. Finding others is a later
  concern, not part of starting.

### What this requires

- An app that says nothing gets something usable. Zero configuration is a real case.
- No store is privileged. Each is its own crate, chosen independently, and a path-shaped
  constructor is a convenience over that — never the only way to say it.
- No protocol, decoder, applier, or capability is ever named at startup.
- Construction does no I/O and waits for nothing. It returns, or it fails locally.
- Starting against storage that was used before recovers what was there — including work
  that was signed and had not yet reached every relay it was headed for.
- The only reasons starting can fail are local: the path cannot be used, or what is there
  cannot be read.
- Being logged in is not a precondition for existing.

---

## The shape of it

An app holds one thing. Everything goes through it.

There is an account logged in. Everything the app does, it does as that account, unless it
says otherwise for one call.

```
the app publishes a note
    -> signed by whoever is logged in
    -> sent over that account's connection to each relay, or an anonymous one

the app publishes a note as bob
    -> signed by bob, sent over bob's connection, or an anonymous one
    -> whoever is logged in is unaffected, before and after
```

```rust
fava.log_in(alice_signer)?;

fava.publish(note);                    // alice signs, alice's connection
fava.with_account(bob).publish(note);  // bob signs, bob's connection

// Sign as one, send over the other's connection.
let evt = fava.with_account(bob).sign(note)?;
fava.publish(evt);                     // bob's event, alice's connection

// Who is acting, right now.
fava.current_account()
```

Naming an account is the only knob. There is no other way to say who is acting.

---

## Signers

A signer is whatever can produce a schnorr signature for a pubkey. It lives outside fava, in its
own crate, and the app brings the one it wants.

```
the app logs in with an nsec it holds in memory
    -> signing is immediate and always answers

the app logs in over NIP-46, to a bunker on someone's phone
    -> signing waits for a person to approve
    -> that person may be asleep
    -> the phone may be unreachable now and reachable in a minute

the app runs in a browser and logs in through a NIP-07 extension
    -> the extension may not be there at all
    -> the person may dismiss the prompt
```

So signing is neither instant nor certain. Anything needing a signature can wait, in the same
way publishing waits for a connection.

An unavailable signer is not a refusing one. "I cannot reach it right now" and "the person
said no" are different answers, and the app can tell them apart.

```
the app publishes while its signer is unreachable
    -> the publish waits
    -> the signer comes back
    -> the publish carries on by itself

the app publishes and the person declines
    -> the publish is refused, and says so
    -> nothing retries
```

The app can ask whether signing is possible right now, before doing anything that needs it,
and get an answer that is true at the moment it reads it.

```rust
// The app picks the sort it wants; each sort is its own crate.
let signer = fava_signer_local::from_secret_key(sk);
let signer = fava_signer_nip46::connect("bunker://…")?;

// Logging in is what ties an account to the thing that can sign for it.
fava.log_in(signer)?;

// More than one account can be known at once. One of them is current.
fava.log_in(bob_signer)?;
fava.publish(builder);                    // the current account signs
fava.with_account(bob).publish(builder);  // bob's signer signs

// Whether it could sign now, without asking it to.
fava.signer_status(bob)
```

### What this assumes

- The app supplies signers. Fava ships none and knows no particular sort.
- Each sort of signer is its own crate. Supporting a new one is adding a dependency, not
  changing fava.
- Signing can take arbitrarily long, and can fail in ways that are temporary.
- An account fava holds no signer for can still be read about. It just cannot act.

### What this requires

- Waiting for a signature is waiting, not failure. No timers, no attempt ceilings, no budgets.
- "Unavailable" and "declined" are distinguishable, and only one of them is worth trying again.
- Whether signing is possible is readable at any moment, and never has to be caught as it
  happens in order to be known.
- Asking to act as an account with no known signer fails at once, locally, before anything
  is attempted.
- Several accounts can be known at the same time, each with its own signer.

---

## Asking for events

The app writes a filter — kinds, authors, tags, since and until, the same shape a relay
understands. It gets something back immediately, and that thing changes as more arrives.

```
the app asks for kind 1 from the pubkeys alice follows
    -> it can read what is already known, right now, without waiting
    -> REQs go out to whichever relays should be asked
    -> EOSE from a relay means that relay has finished replaying, not that the app is done
    -> later, it is told there is more, and reads again
    -> it never has to ask again to stay current
```

The app writes one filter, not one filter per relay. Which relays get asked, how many
subscriptions that becomes on the wire, and which of them are still open is fava's business.

```rust
// Opening does not wait. It returns a thing to read.
let feed = fava.observe(Query::events().kinds([1]).authors([alice, bob]))?;

// Read the current answer at any moment. No await.
for note in feed.events() { render(note); }

// Wait only if waiting is what you want.
feed.changed().await;
```

---

## Reactive queries

This is the part that matters most, and the part that is easy to get wrong.

A filter is not a form the app fills in and submits. Parts of it are alive. When one of those
parts changes, the query changes with it, and the app rebuilds nothing.

The live part is a set — of pubkeys, of event ids — that is itself the answer to a query.

```rust
// Not a snapshot of alice's follows. The set of them, as it stands and as it changes.
let follows = fava.follows_of(alice);

// Their notes. When `follows` changes, this feed changes.
let feed = fava.observe(Query::events().kinds([1]).authors(follows))?;
```

The app wrote one filter. Underneath, a kind 3 had to be found, its p tags read, relays chosen
per author, and REQs opened and closed as the set moves. None of that is the app's business.

### Sets compose

```rust
let mine   = fava.follows_of(me);
let bobs   = fava.follows_of(bob);

let mutual   = mine.intersection(&bobs);   // people we both follow
let discover = bobs.difference(&mine);     // people bob follows that I do not
let everyone = mine.union(&bobs);

// Still live. Follow someone new and `discover` shrinks by itself.
fava.observe(Query::events().kinds([1]).authors(discover))?;
```

A set operation produces another live set, never a snapshot. Nothing here is a one-shot
projection the app has to recompute.

### The current account is live too

```rust
// Whoever is logged in, now and later.
let feed = fava.observe(
    Query::events().kinds([1]).authors(fava.follows_of_current_account()),
)?;
```

```
the app opens that feed before anyone has logged in
    -> the set is empty, the query is open, nothing arrives
    -> this is not an error and not "no results"

alice logs in
    -> her kind 3 is found, the set fills, her follows' notes arrive

alice follows carol
    -> carol's pubkey joins the set
    -> carol's notes join the feed, under the same open query

alice logs out
    -> the set empties again
    -> the query is still open, and still the same query
```

### Empty is not the same as unknown

An empty live set has two very different causes, and an app that cannot tell them apart will
show the wrong thing.

```
the set is empty because nobody is followed
    -> "you follow nobody yet" is the honest screen

the set is empty because the kind 3 has not been found yet
    -> "loading" is the honest screen
```

### What this assumes

- A follow list is an event, so it can be missing, stale, or arrive late. That is normal.
- Sets can be large. Ten thousand follows is a real app, not a stress test.
- The app renders from whatever is currently known, repeatedly, and never blocks on a query
  being "finished".

### What this requires

- Opening a query is synchronous and touches no network. It returns something readable.
- The current answer is readable at any moment without awaiting anything.
- Awaiting is opt-in, and only ever means "tell me when this changed".
- Changing a live input never requires closing and reopening the query.
- Set operations yield live sets, and compose to any depth.
- An empty set is distinguishable from an unknown one.
- The app writes one filter. It never writes one filter per relay, nor one query per member of
  a set.
- No limit is required. An app that wants one says so; an app that does not, does not.

---

## Sending events

The app hands over something to publish and gets back a way to watch what happened to it.

```
the app publishes
    -> it learns, per relay, whether it is still trying, or the relay sent OK
    -> a false OK carries the relay's own message, verbatim
    -> "blocked:", "rate-limited:", "invalid:" are the relay's words, not fava's
```

Publishing waits when it has to. If the destination needs a connection, one is made. If the
relay answers with `auth-required:` and a NIP-42 AUTH challenge, the publish parks until that
is answered, then continues on its own. The app does not poll and does not retry by hand.

```
the app publishes to a relay that answers auth-required:
    -> the relay's AUTH challenge arrives
    -> the app is asked whether to sign it
    -> the app can answer later; a person can be asked in between
    -> when the answer is yes, the parked publish carries on by itself
    -> when the answer is no, the publish is refused, and says so
```

```rust
let sending = fava.publish(note)?;

// Per relay, right now. No await.
for (relay, state) in sending.per_relay() { ... }

// Or wait for the next thing to happen to it.
sending.changed().await;

// The relay's own words, when it said no.
sending.rejections()   // ("wss://…", "blocked: pubkey not admitted")
```

There are no attempt limits, no timers, no retry budgets visible to the app.

---

## Saying what you mean

An app that wants to post an article should say "article", not a number and a pile of tags.

Each protocol area is its own crate, and it offers the thing itself, with the fields the thing
obviously has. The app fills them in and hands the result over. Fava is still the only way out.

```
the app wants to post an article
    -> it asks the article crate for an article
    -> it sets a title and some content, because that is what an article has
    -> it hands the article to fava, which publishes it

the app wants something no crate covers
    -> it builds the event itself
    -> it hands that to the same fava, the same way
```

```rust
let mut article = fava_article::new();
article.title = "my article";
article.content = "nice one";

fava.publish(article);
```

Setting a field is setting a field. There is no ceremony, nothing to unwrap on the way in, and
no separate step to turn the thing into an event before it can go.

A protocol crate never publishes. It never opens a connection, never signs, never talks to a
relay. It knows one protocol and nothing else.

### What this assumes

- One crate per protocol area, and supporting a new one is adding a dependency.
- These are the same publishing path, reached more conveniently — not a second one.
- An app can always drop down and build an event by hand when nothing covers what it wants.
- The same crate is where the reading side comes from too, so an app that knows how to write
  articles knows how to ask for them.

### What this requires

- For anything a crate covers, the app never writes a kind number or a tag layout.
- Filling in a field cannot fail. Whatever checking there is happens when it is published.
- A thing that is not complete enough to publish is refused locally, before anything is sent,
  and says what is missing.
- Fava is the only publication door. A protocol crate offers no way to send.
- Nothing about protocol crates is configured at startup. Using one is importing it.

---

## Anything at all

The convenient path is not the only path. An app can hand over any event it likes — any kind,
any tags, any content, its own timestamp — and fava publishes it.

```rust
let mut evt = EventBuilder::new(Kind(1));
evt.tags = [["t", "boobs"]];
evt.content = "sdsdsd";
evt.created_at = 4032432434;

fava.publish(evt);
```

Fava does not know what that is, and does not need to. It signs it with the current account's signer, works
out where it goes, sends it, and reports what happened — exactly as it would for anything else.

```
the app publishes an event of a kind fava has never heard of
    -> it is signed, routed, sent, and OK'd like any other
    -> nothing is registered, declared, or configured first

the app puts tags on it that mean nothing to fava
    -> they are carried through exactly as given
    -> nothing is added, reordered, or removed
```

Nostr grows new kinds constantly, so fava is permanently behind, and an app frequently knows a
protocol fava does not. This is the floor everything else stands on: the article crate and the
follow list are conveniences over this, not privileged paths beside it.

### What this assumes

- The app may know things fava does not, and that is the normal case, not an edge one.
- An event is a small pile of fields. Nothing about it is secret from the app.
- Where the app sets something explicitly, it meant to.

### What this requires

- An unrecognised kind is not an error. There is no list of kinds fava accepts.
- Tags are carried verbatim. Fava neither adds, removes, reorders, nor validates them.
- A timestamp the app set is the timestamp used. Fava manages timestamps only where it is
  managing versions on the app's behalf, and then it says so.
- Publishing a hand-built event is the same act as publishing anything else — same signing,
  same routing, same waiting, same reporting.
- Nothing is registered in advance. An app never tells fava about a kind before using it.

---

## Routing — where things go

The app usually does not say which relays. Routers work it out.

A router is one opinion about where an event should go, or where a question should be asked.
They are separate, each is its own crate, and the app composes the ones it wants:

- **The app router.** The relays the app itself was given. Always in play.
- **The outbox router.** A person's own kind 10002 relay list — the relays they mark as write,
  and the ones they mark as read. So a note reaches the people following its author, and a
  question about someone is asked where that someone actually writes. This is the outbox model.
  It has to be told indexer relays, because a kind 10002 must be found somewhere before it can
  be used, and the person's own relays are precisely what is not yet known.
- **The hints router.** Relays an event was seen on, or that an e or p tag pointed at as
  carrying it.
- **The fallback router.** Somewhere to go when none of the others has anything to say.

Their opinions are gathered and used together. No router is consulted about whether another
router was right.

```
the app asks for alice's notes
    -> her own list says where she writes
    -> that is where the question goes
    -> the app named no relay

the app publishes a note
    -> the account's own list says where its readers are looking
    -> the app's own relays are used as well

the app names relays for one call
    -> those are the relays
    -> nothing else is consulted for that call
```

```rust
// The app says which routers are in play, and each is its own crate.
let fava = Fava::at(path)?
    .router(fava_router_app::relays(["wss://relay.damus.io"]))
    .router(fava_router_outbox::indexers(["wss://purplepag.es", "wss://relay.nostr.band"]))
    .router(fava_router_hints::new())
    .router(fava_router_fallback::relays(["wss://relay.damus.io"]));

// An app that says nothing gets a sensible set.
let fava = Fava::at(path)?;

// The normal case: nobody says where.
fava.publish(article);
fava.observe(notes_by(alice));

// Overriding, for one call only. No router is consulted.
fava.to([relay1]).publish(article);

// Where would this go, without sending it, and which router said so.
fava.destinations_for(&query)
```

Composing routers is the third startup decision, alongside where data lives and which relays
the app brings. An app that names none gets a working default; an app that wants only its own
relays says so by composing only that one.

A kind 10002 is itself just an event. Fava asks for it the same way it asks for anything, which
means it can be absent, stale, or arrive late — and something sensible has to happen anyway.

### What this assumes

- Relay lists are kind 10002 events, published by their owners, read like any other event.
- The app's own relays are a small, deliberate set, not a directory.
- Lists are routinely missing, out of date, or wrong. That is the normal condition, not an
  error.

### What this requires

- Not naming relays is the ordinary case, and it must work.
- The app's own relays are always considered. A person's list adds to them, never replaces
  them.
- Naming relays for one call replaces the decision entirely. It does not merge with what would
  have been chosen.
- The app can ask where something would go without sending it.
- The app can find out why a relay was chosen — which router put it there.
- Routers are separate crates. Adding one is a dependency; removing one is composing without
  it. There is no setting that turns a router half-on.
- A person with no list is not a failure. Something still happens, and the app can tell the
  difference between "nobody knows where" and "nowhere to send".

---

## Changing something that already exists

Replaceable and addressable events are not new events but new versions of one — a kind 3 follow
list, a kind 10003 bookmark list, a kind 0 profile, a kind 30023 article. The app says what it
wants changed. It never restates the whole thing.

```rust
let follow = bob.follow(alice);
fava.publish(follow);
```

That is the app saying "bob follows alice". It is not the app saying "bob's follow list is now
exactly this". The difference is the entire section.

```
the app adds alice to bob's follows
    -> fava goes looking for bob's current kind 3
    -> relay3.com turns out to hold one with a newer created_at than anything seen before
    -> alice's pubkey is added as a p tag to THAT event
    -> the result goes to every relay this was meant for, not only relay3.com
    -> its created_at is set so relays accept it as the newer version

a newer kind 3 turns up while this is still in flight
    -> the change is applied again, to the newer one
    -> what gets published is the newer list with alice's p tag added
```

The dangerous case is the one that looks like success:

```
the app adds alice to bob's follows, and bob's kind 3 cannot be seen anywhere
    -> a kind 3 containing only alice is NOT published
    -> being unable to see it is not the same as it not existing
    -> the app is told, and bob's follows are not destroyed
```

An app must never be able to wipe a list by editing it. Not seeing something is never
permission to replace it.

### What this assumes

- These events replace rather than patch. There is no protocol-level "add one entry".
- Different relays legitimately hold different versions, and none of them is authoritative.
- The app does not know which version was current, and should not have to.
- Timestamps are how the network decides which version wins, so they are fava's problem and
  never the app's.

### What this requires

- The app expresses a change. It never has to fetch, modify and resend a whole document.
- The change is applied to the newest version fava can find — not the newest one it happens to
  have lying around.
- If a newer version arrives before publishing, the change is applied to that one instead.
- A prior version that cannot be seen is never treated as absent. That case refuses and says
  so; it never publishes a replacement built on nothing.
- The result carries a timestamp that genuinely supersedes what it replaces.
- The result goes everywhere this publish was headed, not merely where the newest version was
  found.

---

## What the app can find out

The app can ask what is going on. It gets facts, not advice.

```
the app asks about a relay
    -> whether there is a connection, and what state it is in
    -> whether it is authenticated, and as whom
```

```rust
fava.relay("wss://relay.damus.io")     // connected? authenticated as whom?
fava.relays()                          // every relay fava currently holds open
fava.signer_status(alice)              // could it sign right now
```

Anything the app is told is true at the moment it is read, and can be read again. The app is
never required to remember something it was told in order to know what is true now.

---

## Work that outlives the process

A signed event that has not reached every relay it was headed for is not forgotten when the app
restarts.

```
the app publishes, then the process dies
    -> the event was already signed, so its id is what it always was
    -> on restart the app finds it by that id
    -> it learns which relays sent OK while it was gone, and which never answered
    -> relays that already accepted it are not sent it again
```

```rust
// After a restart, by the id it always had.
let sending = fava.sending(event_id)?;
sending.per_relay();

// Everything still owed a relay.
fava.undelivered()
```

---

## Principles

**One way to do a thing.** Where two spellings exist for one idea, one of them is wrong.

**Under-validate rather than over-validate.** Refusing a caller costs more than letting an
odd case through. Protection against situations nobody will hit is not worth its weight.

**Say what is, not what to do about it.** The app is told the relay refused and what it
said. Whether that is worth retrying is the app's business.

**Nothing is asked for repeatedly.** If the app has to poll to find something out, the
design is wrong.

---

## Not settled yet

- How the app names relays it wants, and when it must.
- What a "description of events wanted" can actually say.
- What groups look like from here.
- Whether an app can read at all while logged out, and what it sees.
- What happens on a relay that never answers.
- Whether an account is named when logging in, or discovered by asking the signer.
- Whether logging out forgets the signer, or only stops it being the current one.
- Whether a signer that has gone away for good is distinguishable from one that is merely
  unreachable, and who decides.
- Whether a half-filled article is refused when published or cannot be built at all.
- How a higher-level thing carries relays, groups, or replies without growing a builder chain.
- What an app does when it wants a protocol crate's thing with one extra tag on it.
- Whether an app can silence one source of relay opinion, or only add to them.
- What happens when a person's list and the relays an event was seen on disagree.
- Whether asking somewhere and publishing somewhere are decided by the same rules or by
  different ones.
- How long fava looks for a prior version before deciding it cannot see one.
- Whether the app can tell which version its change was applied to.
- What happens when two changes to the same list are in flight at once.
- Whether an app can ever say "replace the whole thing" deliberately, and how that is kept
  distinct from failing to see the prior.
- Whether the outbox router's indexer relays are a separate concern from the app's own relays,
  or the same list used for a different purpose.
- How deep a live set can nest before it stops being a good idea.
- Whether a live set can be built from something that is not a query.
- What happens when a set of ten thousand pubkeys meets a relay with a filter size limit.
- Whether "the kind 3 has not been found yet" and "there is no kind 3" are distinguishable
  everywhere they need to be, or only in some places.
