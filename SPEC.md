# What an app can do

This describes fava from the outside: what someone building an app asks for, what they get
back, and what they see change. Nothing here says how any of it works inside.

It is deliberately incomplete. It is the starting point.

Rust appears in places to make a shape concrete. It is illustrative only — names, types and
spellings are not settled by anything written here.

---

## Starting up

An app builds one fava, once, and keeps it for as long as it runs.

"Where things are kept" is not one place. Verified events Fava has learned, and retained
Publication Events that have not yet reached every relay, are different problems with different
answers — one is a cache that can be thrown away, the other is work that must survive a crash.
They are chosen separately. Both still appear through the same EventRecord result level.

A third thing is kept, and fava does not keep it: which accounts are logged in and which is
current. Storing a signer might need a keychain, a fingerprint, or nothing. Only the app knows
which. On startup, the app reconstructs Fava's live account state by adding its public keys,
selecting its current key, and reattaching its signers.

```
the app starts fava with nowhere to keep anything
    -> what it learns lasts as long as the process
    -> enough for a script, a test, a one-shot tool

the app starts fava with a place on disk
    -> what it learned is still there next time
    -> so is every retained Publication Event, with the same id and signature state
```

Nothing about protocols is named at startup. An app that wants to follow someone, or post into
a group, says so at the moment it does it.

One consequence: reapplying a pending edit after a restart needs whatever understands that kind
to be there before recovery runs. How it gets there is not settled. Making the app list it is
not the answer.

Whether to authenticate to a relay is the app's choice, and one choice covers reading and
writing. It should rarely have to write that choice itself: fava knows the user's relay list and
who they follow, so it offers the obvious answers — authenticate to the user's own relays, never
to one their follows have blocked. An app takes one, combines them, or writes its own.

Starting up touches no network. Connections happen when something needs one.

```rust
let fava = Fava::new()
    .cache(FavaSomeCacheAdapter())
    .pending(FavaSomeDurableStoreAdapter())
    .router(FavaSomeRouter())
    .auth(FavaAcceptTheUsersOwnRelays());

// Mixing is normal: throw the cache away, keep the work.
let fava = Fava::new()
    .cache(FavaEphemeralCacheAdapter())
    .pending(FavaSomeDurableStoreAdapter());

// Logging in is a separate act. It can happen later, or never.
fava.log_in(signer);
```

### What this assumes

- One fava per app, held for the life of the process. It is not built per request.
- The app either has somewhere to put files, or deliberately has nowhere.
- Storing seen events and storing undelivered work are different jobs. An app may reasonably
  want one in memory and the other on disk.
- Signing happens outside. Fava is handed something that can sign; it does not generate,
  store, or manage keys.
- A question answerable from the user's relay list or follows is one the app should not have to
  answer itself.
- Where a login is stored is the app's business. Fava never picks the storage and never requires
  a particular kind of it.
- The relays an app names at startup are a small, known set. Finding others is a later
  concern, not part of starting.

### What this requires

- An app that says nothing gets something usable. Zero configuration is a real case: no auth
  policy means it never authenticates, and no session store means it starts logged out.
- Fava ships the auth policies its own knowledge makes obvious, and an app takes one, combines
  them, or replaces them entirely.
- Fava asks the chosen policy before authenticating, and never decides on its own.
- Fava never reads, writes, migrates or chooses account storage. The app restores live accounts
  explicitly from its own representation.
- No store is privileged. Each is a separate concern, chosen independently, and nothing forces
  an app to answer one of them in order to answer another.
- Nothing about protocols is named at startup. An app never declares in advance what it will
  use.
- Recovery can reapply a pending edit only if whatever understands that kind is present.
  Something has to guarantee that, and asking the app to name it is not it.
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
    -> sent over that account's connection to each relay, or an unauthenticated one

the app publishes a note as bob
    -> signed by bob, sent over bob's connection, or an unauthenticated one
    -> whoever is logged in is unaffected, before and after
```

```rust
fava.log_in(alice_signer);

fava.publish(note);                    // alice signs, alice's connection
let as_bob = fava.scoped(Scope {
    account: Update::set(Some(bob)),
    ..Default::default()
})?;
as_bob.publish(note);                  // bob signs, bob's connection

// The follow list produces the edit; the scope says who is acting.
as_bob.publish(follows.add(alice));

// Who is acting, right now.
fava.current_account()
```

Naming an account is the only knob. Nothing else says who is acting: not the event builder, not
not whatever produced it, not a query. Anything that produces something to publish leaves the author
open, and the acting account fills it in.

---

## Relay connections

A pooled read connection is identified before it authenticates by its relay URL and required
account. The same `(URL, required account)` pair shares one relay and connection. Different
accounts, including no required account versus an account, never share that connection. The pool
constructs a missing relay through a URL-only operation, then applies its required account.

Sends are initially written on Main. Only after an `auth-required:` refusal does an eligible
send move to an author connection.

Two things change independently. Where the connection is:

```
disconnected -> connecting -> connected
```

And how far authentication has got:

```
none -> requested -> authenticating -> authenticated(bob)
                  -> rejected
```

`connected` means connected and unauthenticated. Not "public".

```
the app reads relay1 as alice and as bob at the same time
    -> (relay1, alice) and (relay1, bob) are different pooled identities
    -> two independent connections are opened

the app publishes as bob, and relay1 has a connection authenticated as alice
    -> Bob's send is initially written on Main
    -> an auth-required refusal moves the eligible send to Bob's author connection
    -> which connection carries the retry is never ambiguous

a connection is reset
    -> the app can see that it was
    -> whatever was waiting on it learns, and carries on when it comes back
```

Work waiting on a connection waits for the state it needs — connected, or authenticated as
someone — and continues when that arrives. It does not poll, and knows nothing about how
connections are made.

### What this assumes

- Whether a connection is up and who it is authenticated as are independent. Neither implies
  the other.
- Connections come and go for reasons no app controls.

### What this requires

- A pooled read connection is identified by the relay URL and required account, including `None`.
- Equal `(URL, required account)` pairs share; unequal pairs do not.
- The relay construction operation receives only the URL; the pool applies the account afterward.
- Connection state is readable at any moment. A reset is visible to the app.
- Nothing polls a connection to learn its state.
- The unauthenticated state is called unauthenticated.

---

## Authenticating to a relay

A relay can demand authentication before answering a REQ as well as before accepting an event.
Both park the same way. NIP-42 is not a publishing feature.

Answering a challenge is publishing an event to that relay. Nothing more.

```
a relay demands authentication, for a read or for a write
    -> the app's chosen policy is asked, for that relay, that time
    -> a required-account connection accepts only that account
    -> otherwise the policy also says which account authenticates
    -> yes: the challenge is answered, and whatever was waiting carries on
    -> no: that one read or write ends, saying it ended on authentication
```

A "no" terminates the thing that was waiting. It is not a relay failure and not a global state.

What is waiting knows only that authentication stopped it, and that it can carry on if the
connection reaches authenticated.

### What this assumes

- A relay may demand authentication at any time, for reading or writing.
- The same person may answer differently for different relays, and differently on different
  days.

### What this requires

- One policy answers for reads and writes. Not one each.
- The policy is asked per relay and per occasion, not once and cached forever.
- The policy chooses which account authenticates, not just whether to.
- A required-account connection never authenticates as another policy choice, signer, or pending
  sender. A mismatch or signing failure is treated like a decline, with no substitute AUTH.
- Without a required account, a pending sender can still provide ordinary send-only AUTH.
- A refusal ends the read or write that provoked it, and says that is why it ended.
- Nothing guards against answering a challenge from the wrong relay. Not worth the machinery.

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
let signer = FavaLocalSigner(nsec);
let signer = FavaNip46Signer("bunker://…");
let signer = FavaNip07Signer();

// Logging in is what ties an account to the thing that can sign for it.
fava.log_in(signer);

// More than one account can be known at once. One of them is current.
fava.log_in(bobs_signer);
fava.publish(note);                    // the current account signs
fava.scoped(Scope {
    account: Update::set(Some(bob)),
    ..Default::default()
})?.publish(note);                     // bob's signer signs

// Whether it could sign now, without asking it to.
fava.can_sign_as(bob)
```

### What this assumes

- The app supplies signers. Fava ships none and knows no particular sort.
- Each sort of signer is its own crate. Supporting a new one is adding a dependency, not
  changing fava.
- Signing can take arbitrarily long, and can fail in ways that are temporary.
- An account fava holds no signer for can still be read about. It just cannot act.
- A signer is never gone for good. It is down. The account stays known for the current process;
  whatever provides that sort of signer can offer it again.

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

Query, count, watch and subscribe all read the same event level. Every result
has one shape: an `EventRecord` containing one Event and the sources that
contribute it. The app's retained publications enter that level immediately
with trusted `Source::Local`; verified relay input enriches the same record
rather than creating another result kind.

```rust
// Opening does not wait. It returns a thing to read.
let feed = fava.observe(Query().kinds([1]).authors([alice, bob]));

// Read the current answer at any moment. No await.
for note in feed.events() { render(note); }

// Wait only if waiting is what you want.
feed.changed().await;
```

---

## Reactive queries

Parts of a filter are alive. When one changes, the query changes with it and the app rebuilds
nothing.

The live part is a set — of pubkeys, of event ids — that is itself the answer to a query.

```rust
// Not a snapshot of alice's follows. The set of them, as it stands and as it changes.
let follows = fava.follows_of(alice);

// Their notes. When `follows` changes, this feed changes.
let feed = fava.observe(Query().kinds([1]).authors(follows));
```

The app wrote one filter. Underneath, a kind 3 had to be found, its p tags read, relays chosen
per author, and REQs opened and closed as the set moves. None of that is the app's business.

A filter nests. What an author axis wants can itself be a filter, to any depth.

```
kinds [30023]
  authors <- kinds [3], authors [the current account]
```

and deeper, which is how a real feed is expressed — every chat message in every group that the
people I follow have saved:

```
kinds [39000, 39001, 39002]
  #d <- kinds [39002]
          #p <- kinds [3], authors [the current account]
```

The app writes that, not the three rounds of REQs underneath it.

### What comes out has to be cleaned before it goes in

A kind 3 written by a broken client contains entries that are not pubkeys — `["p", "_@f7z.io"]`.
Fed to the next level unfiltered, that asks a relay for nonsense.

A nested filter says how its output is reduced before it becomes the next filter's input. That
reduction is declarative, not a callback the app supplies: it crosses into other languages and
runs on every change, and a closure is wrong for both.

### Sets compose

```rust
let mine   = fava.follows_of(me);
let bobs   = fava.follows_of(bob);

let mutual   = mine.intersection(&bobs);   // people we both follow
let discover = bobs.difference(&mine);     // people bob follows that I do not
let everyone = mine.union(&bobs);

// Still live. Follow someone new and `discover` shrinks by itself.
fava.observe(Query().kinds([1]).authors(discover));
```

A set operation produces another live set, never a snapshot. Nothing here is a one-shot
projection the app has to recompute.

### The current account is live too

```rust
// Whoever is logged in, now and later.
let feed = fava.observe(
    Query().kinds([1]).authors(fava.follows_of_current_account()),
);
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
relay demands authentication first, the publish parks until that is settled and then continues
on its own. The app does not poll and does not retry by hand.

```rust
let sending = fava.publish(note);

// Per relay, right now. No await.
for (relay, state) in sending.per_relay() { ... }

// Or wait for the next thing to happen to it.
sending.changed().await;

// The relay's own words, when it said no.
sending.rejections()   // ("wss://…", "blocked: pubkey not admitted")
```

There are no attempt limits, no timers, no retry budgets visible to the app.

Publication admission and relay delivery have different trust boundaries. A
builder enters local observation as a complete Event with its final id and an
all-zero signature. That signature means signing remains; it is never stored as
a verified accepted event or sent to a relay. Events verifies id and signature
before accepted storage, and Publications sends only that verified
real-signature Event. Replies and ordinary tags may reference the local Event,
but a repost verifies the target before embedding it as NIP-18 content.

A relay that answers is waited on. A relay that cannot be reached is not waited on forever.

```
the app publishes to r1, r2 and r3, because bob reads there
    -> r1 and r2 accept
    -> r3 cannot be reached, so r4 and r5 from bob's list are tried instead
    -> none of the three can be reached
    -> the publish is good enough: it is finished, not stuck
    -> the app is told bob was only reached at r2
```

Good enough is terminal. The publish is finished and can be forgotten. How hard to try before
calling it — whether an unreachable relay gets one more attempt later, and how much later — is
not settled.

Substitution is immediate: an unreachable relay is replaced by the next in that person's list at
once, not after a wait. Only unreachable relays. A relay that answers is never given up on; it
will say yes or no.

---

## Saying what you mean

An app that wants to post an article should say "article", not a number and a pile of tags.

Each protocol area is its own crate, offering the thing itself with the fields it has. The app
fills them in and hands the result over. Fava is still the only way out.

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

A crate extends the builder rather than wrapping it. What comes back is the same thing, so
another crate can add to it and the app can add a tag nothing knows about:

```rust
let post = EventBuilder(kind: 1)
    .content("hello both rooms")
    .simple_group(&a)
    .simple_group(&b)
    .tag(["something made up", "value"]);

fava.publish(post);
```

Nothing becomes a wrapper, a plan, or a different type on the way through. One event can belong
to two groups.

Reading a group is an ordinary query. A group crate hands back a filter and decodes what comes
past; it runs no observation of its own. Managing one is what it is for — create, edit metadata,
invite, join, promote, archive — so an app never writes a bare kind number or a raw protocol tag.
The list of groups a person has saved is an ordinary replaceable list, edited like any other.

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
let mut evt = EventBuilder(kind: 1);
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
  question about someone is asked where that someone writes. This is the outbox model. It has
  to be told indexer relays: a kind 10002 must be found somewhere before it can be used, and
  the person's own relays are what is not yet known.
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
let fava = Fava::new()
    .router(FavaAppRelaysRouter(["wss://relay.damus.io"]))
    .router(FavaOutboxRouter(indexers: ["wss://purplepag.es"]))
    .router(FavaHintsRouter())
    .router(FavaFallbackRouter(["wss://relay.damus.io"]));

// The normal case: nobody says where.
fava.publish(article);
fava.observe(notes_by(alice));

// Overriding for one scoped snapshot. No router is consulted.
fava.scoped(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([relay1])),
        ..Default::default()
    },
    ..Default::default()
})?.publish(article);

// Where would this go, without sending it, and which router said so.
fava.destinations_for(query)
```

Creating or applying a scope fails immediately if its resolved context combines
`exclusive_relays` with enabled routing. No handle is returned and a rejected
default update changes nothing. `on_relays` remains valid with routing enabled;
explicit exclusivity with omitted routing remains valid because it resolves
routing to false.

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

That says bob follows alice. It does not say bob's follow list is now exactly this. Everything
below turns on that difference.

```
the app adds alice to bob's follows
    -> fava goes looking for bob's current kind 3
    -> relay3.com turns out to hold one with a newer created_at than anything seen before
    -> alice's pubkey is added as a p tag to THAT event
    -> the result goes to every relay this was meant for, not just relay3.com
    -> its created_at is set so relays accept it as the newer version

a newer kind 3 turns up while this is still in flight
    -> the change is applied again, to the newer one
    -> what gets published is the newer list with alice's p tag added
```

The case that looks like success:

```
the app adds alice to bob's follows, and bob's kind 3 cannot be seen anywhere
    -> a kind 3 containing only alice is NOT published
    -> being unable to see it is not the same as it not existing
    -> the app is told, and bob's follows are not destroyed
```

An app must never wipe a list by editing it. Not seeing something is not permission to replace
it.

Wiping on purpose is a different act, and it exists:

```rust
let list = fava_nip51::bookmarks();
list.add(item);
list.remove(other);
list.reset();          // deliberately, the whole thing goes
list.save();
```

Replacing the whole thing is said out loud. It never happens because a prior could not be
found.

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
- The result carries a created_at that supersedes what it replaces.
- The result goes everywhere this publish was headed, not only where the newest version was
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

A publish is durably accepted the moment the app asks for it, before signing and before any
relay is reached. Nothing is forgotten on restart.

Signing can take a while; the signer may be a phone, and the phone may be asleep. The event does
not wait to exist.

```
the app publishes while its signer has not answered yet
    -> the publish is accepted and stored
    -> the event appears immediately in every observation that matches it
    -> it carries the real pubkey, because that is known
    -> its author, timestamp, body and id are final
    -> its signature is all zero, which says signing remains
    -> signing replaces only that signature; the id and result do not change
```

An app never keeps its own copy of what it just wrote in order to show it. What it wrote arrives
the way everything else arrives.

```
the app publishes, then the process dies
    -> on restart the app finds the same work again
    -> it is found by the final id it had from admission
    -> its Event appears through the same EventRecord result as before
    -> it learns which relays sent OK while it was gone, and which never answered
    -> relays that already accepted it are not sent it again
```

```rust
// After a restart, by the id it always had.
let sending = fava.sending(event_id);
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

- Whether one observe can carry more than one query, so that different branches of a feed can
  be scoped to different relays — including per-group scoping in a single group feed.
- How the app names relays it wants, and when it must.
- Whether an app can read at all while logged out, and what it sees.
- How hard to try a relay that cannot be reached before calling a publish good enough.
- How long fava looks for a prior version before deciding it cannot see one.
- What happens when two changes to the same list are in flight at once.
- Whether an app can silence one source of relay opinion, or only add to them.
- What happens when a person's list and the relays an event was seen on disagree.
- Whether asking somewhere and publishing somewhere are decided by the same rules or by
  different ones.
- Whether an account is named when logging in, or discovered by asking the signer.
- Whether logging out forgets the signer, or only stops it being the current one.
- How deep a live set can nest before it stops being a good idea.
- Whether a live set can be built from something that is not a query.
- What happens when a set of ten thousand pubkeys meets a relay with a filter size limit.
- Whether "the kind 3 has not been found yet" and "there is no kind 3" are distinguishable
  everywhere they need to be, or only in some places.
