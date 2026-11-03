# fava-repl

fava2's own API, evaluated at a prompt or from a script. A session reads like the fava code an app
writes: calls on fava's own types. Nothing in fava2 depends on this program. It proves fava2 works
end to end against real relays, and its showcases show what an app writes to do a thing.

```sh
tools/cargow run -p fava-repl                          # a person types
tools/cargow run -p fava-repl < some-script.txt        # a script runs
tools/cargow run -p fava-repl -- --event-cache x.db    # the event cache in a SQLite file
tools/cargow run -p fava-repl -- --app-router-relay wss://r.example   # install the app router: every read and publication also goes there; it is $app_router
tools/cargow run -p fava-repl -- --routers app,outbox,fallback       # install all three routers, empty: $app_router, $outbox_router, $fallback_router
tools/cargow run -p fava-repl -- -c work.toml          # the settings from this file instead of the default one
tools/cargow run -p fava-repl -- --var indexer=wss://purplepag.es < script.txt   # $indexer is "wss://purplepag.es"
```

## Settings

The event cache and the routers must exist before the first line. They are the session's
settings, and one of these chooses them, in this order:

1. **Flags.** `--event-cache <path>` keeps the event cache in a SQLite file (it is in memory
   otherwise), `--routers app,outbox,fallback` installs those routers empty, and
   `--app-router-relay`, `--outbox-router-relay` and `--fallback-router-relay` (repeatable) install
   a router with a relay. When one of these is given, the config file is ignored.
2. **`setup!`**, the first statement of a script: it names the same settings, and the session is
   built from it (before it, the prompt is plain `fava`).
3. **The config file**, `$XDG_CONFIG_HOME/fava-repl/config.toml` (`~/.config/fava-repl/config.toml`
   without `XDG_CONFIG_HOME`), read only if it exists. `-c <path>` reads that file instead, and it has
   to exist. The flags that choose the session and `setup!` keep the file out of the run.
4. **The defaults**: an event cache in memory and no router.

```toml
[event_cache]
adapter = "sqlite"                 # "memory" (the default) or "sqlite", which needs a path
path = "~/.local/share/fava-repl/events.db"

[routers.app]                      # a router that has a table is installed
relays = ["wss://relay1.example"]

[routers.outbox]
relays = ["wss://purplepag.es"]    # the outbox router's indexers

[routers.fallback]                 # `relays` may be left out
```

An unknown key or adapter is an error. Routers run in the order app, outbox, fallback, whatever the
order they are written in; each installed one is the predefined `$app_router`, `$outbox_router` or
`$fallback_router`.

A script declares its own session with the same fields, as the first statement. A router is a
table with `relays`, as in the file, and the values are literals and the `$names` that `--var`
bound:

```
setup!({ event_cache: { adapter: "sqlite", path: $cache }, routers: { outbox: { relays: [$indexer] }, fallback: {} } })
```

`setup!` is an error anywhere but first, and with `-c` or a flag that chooses the session. A script
that begins with it never reads the config file. `--var <name>=<text>` (repeatable) binds `$name`
to text before the first statement; it is how a script gets a relay, an indexer or a cache path
without a hand-edited copy. The fixture launcher fills the addresses of its relays in:
`run-supervised.py --profile ordinary --relay-bin <relay> -- fava-repl --var relay={relay}`. A
value is checked where it is used.

## Showcases

Each directory under [`modules/`](modules/) is one thing an app does: the code that gives it to the
REPL (if it needs any), a README that tells it in runnable lines, and its scripts, each a Cargo and
Bazel test against real local relays. The crates' own READMEs are the reference for each method.

| Showcase | What an app does |
| --- | --- |
| [`account`](modules/account/) | A user joins, keeps a key backup, signs in, posts, adds a second account and switches; a "my posts" column follows the signed-in account. Binds `fava_signer_local`. |
| [`event_builder`](modules/event_builder/) | A client posts a note, replies in a thread, comments on and shares an article, restores a saved draft, and catches an altered note. Binds `fava_event_builder`. |
| [`nip19`](modules/nip19/) | A client shares profile, note and article links, links to what a reply answers, and opens a pasted link. Binds `fava_nip19`. |
| [`publication_progress`](modules/publication_progress/) | A post goes out: signed, each relay's answer, a retry after a refusal, routed targets, a cancel. Binds `fava_publications` and draws a live publication as a card. |
| [`replaceable_update`](modules/replaceable_update/) | A "Following" screen follows someone and keeps the rest of the list; an edit that arrives late does not overwrite a newer list. Binds `fava_follows`. |
| [`feed`](modules/feed/) | One `Feed` over two relays' sources merged newest first, extended by `load_older`; a `Feed` is drawn as a card with an `l` key to load older. A signed-in user's "Following" feed: following someone adds their notes, unfollowing removes them (`follows`, a live `Filter`). |
| [`subscriptions`](modules/subscriptions/) | Scopes and subscriptions: backfill, live arrival, EOSE, relay admission, deletion, `close`, `stop`, `limit`; a `Subscription` is drawn as a card. |
| [`relays`](modules/relays/) | Reads the relay pool: which relays it holds, their REQs, their holders and EOSE, and a relay's NIP-11 document. Binds `fava_relay_pools` and `fava_relay` and draws them as cards. |
| [`routing`](modules/routing/) | Reads with no relay named, sent where fava-router-outbox and fava-router-fallback choose. Binds both routers and the session's `routing` module. |

`fava`, `fava_primitives` and `fava_live` (`modules/fava.rs`, `primitives.rs`, `live.rs`) are
what every showcase uses. `modules/fixture` is what the scripts need that fava does not give:
`seed` and `occurrences`. It has no README.

NIP-29 groups, interactive AUTH and the group-dependent composed feed remain desired capabilities
whose implementations are absent, so no showcase claims them (`docs/specs/e2e-apps.md`).

A session, with what it prints (a script prints each result as one JSON value on one line; a
terminal indents and colours it):

```text
$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
# {"npub":"npub1…","pubkey":"3bf0…"}
$draft = EventBuilder::new().kind(1).set_content("hello").tag_pubkey($alice)
$note = $alice_signer.sign($draft)
$note.verify()
# null
assert_eq!($note.pubkey, $alice.pubkey)
```

The design is `docs/specs/e2e-apps.md` (A11, A13, A14, A48 to A52, A60, A66 to A87).

## The language

- **Statements.** A macro call `name!(..)`, or `[ $name = ] expression`. `#` starts a comment; a blank
  line does nothing. A `winnow` parser reads each statement; nothing after parsing re-reads text.
- **Expressions.** `Path::function(args)`, `$value.method(args)`, `$value.field`, `$value.0`,
  `$list.count`, and JSON literals whose members may be expressions (`[$alice, $bob]`,
  `{ authors: [$alice] }`). An object key is a name (`kinds`), `#` and a letter (`#e`) or a
  quoted string. There are no other bare words: text is a quoted string, so a relay is
  `"wss://a"`.
- **Struct literals.** `Path { field: expr, .. }` builds a struct or a struct-like enum variant as
  Rust writes it: `Nip19::Nprofile { public_key: $bob, relays: ["wss://a"] }`. Every field is
  written (an `Option` takes `null`), in any order, and each converts by its Rust type like an
  argument. An unknown, repeated or missing field is an error naming it. A `{` right after a path
  is a struct literal; an object (`{ k: v }`, `{"k": v}`) starts a value, so the two never
  read alike. A tuple variant or function is called with `( )`, and writing the other form fails
  naming the right one.
- **Strings** decode JSON's escapes plus `\$`, may contain line breaks, and interpolate
  `${name.field}`: text as it is, a public key as hex, anything else as one line of JSON. A `$` not followed by `{` is
  text.
- **Continuation.** A string, bracket or parenthesis left open, or a trailing `\`, continues on the
  next line: at a terminal Enter asks the parser (Alt-Enter always breaks the line), and a script joins lines
  while the statement is unfinished. A chain broken over lines continues only inside an open
  bracket or after a `\`. An error points at the line the statement starts on.
- **`$fava`** is the session's `Fava`, the one name a session starts with, besides the `$names`
  that `--var` bound and the installed routers. `drop($x)` ends a value.
- **Printing.** A statement that is an expression prints its value. A call that returns `Ok(x)`
  gives `x`, `Err(e)` fails the line, `Some(x)` gives `x`, `None` and `()` give `null`.

## Values and ownership

A variable holds plain data or a value of a Rust type the bindings know. A binding renders its type
as one JSON value: an `Event` as its serialization, an `EventBuilder` as its seven fields (`id`,
`pubkey`, `created_at`, `kind`, `tags`, `content`, `sig`, unset ones `null`), a `PublicKey` that is
a statement's whole value as `{ npub, pubkey }` and as hex inside another value, a `LocalSigner` as
`{ private_key, public_key, nsec, npub }`, a `PublicationState` as its serialization
(`{ record, signing_error }`; a record's `id` is hex text, its `answers` an object keyed by relay URL
holding `{"Accepted": {"message"}}` or `{"Refused": {"message"}}`). `.name` reads the Rust value of a public field where the type has
one and the REPL binds the field's type (`$event.pubkey` is the `PublicKey`, so
`$event.pubkey.to_hex()` calls a method on it), else a field of the rendering (`$event.kind`,
`$signer.nsec`). `assert_eq!` and interpolation show a key as hex, so
`assert_eq!($event.pubkey, $alice.pubkey)` holds. Keys print sorted.

Arguments and receivers follow the Rust signature:

- `&self` and `&T` use the bound value. `self` and `T` take a clone when the type is `Clone`, so
  `$d.kind(1)` prints the new builder and leaves `$d` as it was. A line that is only such a call on
  a variable also prints `not bound: $d is unchanged; $d = $d.kind(1) keeps it`.
  Chaining needs one binding: `$d = $d.kind(1).tag_pubkey($alice)`.
- A type that is not `Clone` is moved, as in Rust: the variable is then unbound, and using it fails
  `$sub was moved on line N`. `drop($x)` moves and drops. `$y = $x` clones a `Clone` value and
  moves any other.

## Arguments convert to the parameter's type

Text converts to a `RelayUrl`; to a `PublicKey` from hex, `npub` or `nprofile`; to an `EventId` from hex, `note` or `nevent`; to private-key bytes from hex, `nsec` or
`ncryptsec1…`, which asks for one `Password:`. A number converts to a `Kind`, `Timestamp` or
integer. Where a `Filter` is expected (`subscribe`, `query`), an object literal converts to the
live `Filter` field by field (`ids`, `authors`, `kinds`, `since`, `until`, `limit`, `#<letter>`):
`$fava.subscribe({ kinds: 1, authors: $follows })`. A field that takes a list also takes one value
(`kinds: 1` is `[1]`), and any `$variable` there keeps its value, a `Live` staying live. A bad
field is an error naming it. `Filter::new().kinds(1)` builds the same `Filter`. An array of strings is a `Tag`; an array converts item by item to a `Vec<T>`.
`LocalSigner` passes where an `Arc<dyn Signer>` is expected. No other conversion exists: a draft
where an `Event` is expected fails naming `EventBuilder`. A failed conversion is the REPL's own
error, naming the parameter and its Rust type.

The password prompt exists only at a terminal. In a script the conversion fails with `a password is
needed but this input cannot ask for one`, and a binding (`$e = ...`) captures that one error. The
password is read outside the grammar, verbatim, masked with `*`; Ctrl-C or Ctrl-D cancels. Its wait
does not count against the 30 s deadline.

## Errors and checks

`$x = <expression>` binds `{ "error": true, "message": ".." }` and continues when a function or
method the expression calls returns `Err`; the message is the error's `Debug` form
(`VerifyError::Id` reads `Id`). The first `Err` in a chain stops it. Errors the REPL raises itself
(parse errors, an unknown name, a module not mounted, an argument that does not convert, a
missing argument in a script, an unbound or moved variable, the 30 s deadline) end the script, and
nothing captures them. A script's first failing statement prints `line N: message` to standard
error and the process exits 1.

A call with fewer arguments than its function has parameters asks, at a terminal, for each missing
one by its Rust name and type (`kind: impl Into<Kind>`), and fails in a script.

## Macros

`name!(..)` is the REPL's own, as Rust's `assert_eq!` and `println!` are Rust's. A macro takes its
arguments as unevaluated expressions and decides itself which to evaluate, and when. The macros are
always available. A macro is a statement of its own: it is not bound (`$x = assert!(..)`
fails), chained or passed, and a `!` call is never a fava method (`$x.assert!(..)` fails). No fava
operation is a macro, and no statement starts with `/`.

| Macro | Effect |
| --- | --- |
| `assert_eq!(a, b)`, `assert_ne!(a, b)` | Fails unless the two values are (not) equal. Both compare as the JSON they print, so `assert_eq!(1, 1)` holds and `assert_eq!("1", 1)` does not. A missing variable, field or index is an error. |
| `assert!(<expression>)`, `assert!(a == b)`, `assert!(a != b)` | Fails unless the expression evaluates to `true`; the comparison forms are `assert_eq!` and `assert_ne!`. |
| `wait!(a == b)`, `wait!(a != b)` | Evaluates the comparison as `assert!` does. While it fails, waits for a change of any live value the evaluation read (a `Live`, or a subscription's `events`) and evaluates again. Fails when every live value it waits on has closed, when the evaluation read none (`nothing in this line can change`), or at the 30 s deadline, showing the last value it found. |
| `help!()`, `help!(path)`, `help!($x)` | Lists the forms and mounted modules; an item's functions; a value's methods and fields, with their Rust signatures and doc lines. |

A macro with the wrong number or shape of arguments is a parse error naming its form; a macro never
asks for a missing argument.

## Live values and subscriptions

A `Live<T>` (`Subscription::requests()`, `Fava::publication(id)`, `Relay::nip11()`,
`FavaRelayPools::relays()`) is its current `T`: a statement that is one prints it, `.name` reads a
field of it, and `$live.snapshot()` is the `T` as it is now. A variable bound to one keeps the
`Live`, so reading it again shows the new value. `wait!` is how a script waits for one.

`$fava.subscribe(filters)` is Rust's `subscribe(..)` builder, with the relay settings
`.on_relays([..])`, `.only_on_relays([..])` and `.use_relays(bool)`, `.with_session(..)`,
`.accepted_staleness(seconds)`, `.groupable(bool)` and `.start()`. `$fava.publish(event)` takes the
same relay settings and `.with_session(..)`, and `$fava.query(filters)` takes `.only_on_relays([..])`
and ends in `.get()`. There is no relay default: a relay is chained on each, or routers choose it,
and the session's settings (`--app-router-relay <url>`, the config file or `setup!`) install the `AppRouter` router with those relays, defined as `$app_router` ([`routing`](modules/routing/README.md)). The REPL has no closures, so the callbacks are the collector
`.start()` attaches. The `Subscription` it returns holds the
events collected, `$sub.events` (newest first) and `$sub.event_count`, what its relays said,
`$sub.heard` (`eose`: the relays that sent EOSE, `closed`: relay to its CLOSED message, `skipped`:
relays not asked because a recent check covers them, `events_seen`: verified events seen, repeats
included, forged or deleted ones not), and fava's `requests()`. A `Subscription` is not `Clone`, so it is moved: `$copy = $sub` unbinds
`$sub`, and `drop($sub)` closes it once no `Live` taken from it is still bound. `$sub.close()`
releases the relay REQs at once while such a `Live` is bound (events still reach `$sub` by other
means), and `$sub.stop()` also stops delivery. A `Live` taken from it (`$sub.requests()`) keeps it
alive while that variable is bound.

## Live widgets

At a terminal, a line that binds a variable to a value with a widget (a `Live` holding a type
with one, or a `Relay`) puts a chip for it on a status bar under the prompt, in place of the
value's JSON. A line that binds nothing registers no widget. The chip is one line of glyphs and
numbers that follows the value while you type other lines; the variable's name shows only while
the chip is focused:

```text
$p = $fava.publication($fava.publish(EventBuilder::new().kind(1).set_content("hello").finalize($k.public_key())).with_session($k).only_on_relays(["ws://127.0.0.1:9"]).start())
$sub = $fava.subscribe({ kinds: 1, limit: 5 }).only_on_relays(["ws://127.0.0.1:9"]).start()
$pool = $fava.relays().relays()
```

```text
fava>
 ⠹ 0/1   ◐ ↓0   1/1 ●
⌥↓ status bar
```

| widget | chip | meaning |
|---|---|---|
| publication | `⠹ 1/2`, `✓ 2/2`, `◑ 1/2`, `✕ 0/2`, `■ 0/2`, `✎` | spinner while sending with relays answered over targets; delivered, partly delivered, refused, stopped (accepted or answered over targets); awaiting a signature |
| subscription | `◐ ↓37` | `◐◓◑◒` waiting for EOSE, `●` EOSE received, `✕` a relay closed its request, `○` no relay requests; events collected |
| relay | `● damus.io ⇄2` | `●` connected, `✕` last attempt failed, `○` not connected; host; REQs on the wire |
| relay pool | `3/4 ●` | relays connected over relays; the dot is green, amber or red by how many failed |

Option+Down moves into the bar (iTerm2 works with defaults; Terminal.app needs Settings > Profiles
> Keyboard > "Use Option as Meta key"). There ←/→ move between chips (the focused one shows its
variable, `$p ⠹ 0/1`), Enter expands or collapses its card, `x` takes the chip off the bar (the
value lives on until its variable drops), and Esc goes back to the prompt. An expanded chip is
marked `▾` and its card draws between the output and the prompt; several can be open. Up from a
chip selects the rows of the open cards, ↑ and ↓ move, and the keys the hint lists run an ordinary
line on the value's variable as if you typed it: `s` runs
`$fava.stop_publication($p.record.id)`, and `r` on a relay that refused publishes the
signed event again to that relay only, into `$p_retry`, which gets a chip of its own.

A publication card:

```text
  SENDING   Publication  kind 1                                   ⠋ 1.1 s

  “hello”
  ✓ signed   event 6fa07be0…3cbac705

  ◌ 127.0.0.1:9   sending

  ━━━━━━━━━━━━━━━━━━━━━━━━  0 of 1 relays answered
```

When the value is over, its chip leaves the bar and its summary (`$p: delivered to 1 of 1
relays`) goes into the output at that moment and scrolls with it.

`/show $p` puts a widget on the bar if it is off and expands it; `/hide $p` collapses it to its
chip. These two are instructions to the terminal, not statements: a script rejects them. A script
draws nothing and prints the value as JSON.

The relay pool's relays (`$pool = $fava.relays().relays()`) are a card with a row per relay:
connected, not connected, or failed with the connection error, and its REQ count. `o` on a row
runs `$relay_relay_example = $fava.relays().relay("wss://relay.example")`, whose `Relay` has
its own chip and card: the connection and each REQ with its id, state, EOSE, holders and filters on the Overview tab,
and the NIP-11 document once fetched on the NIP-11 tab (`Tab` on the selected card switches tabs;
expanding the card fetches the document). Neither ends, so each
stays on the bar until you remove it; `x hide` on a card collapses it to its chip.

A `Subscription` is a card too. A `subscribe` line that binds nothing is dropped on the spot, as in
a script, and says so (`dropped: assign it to keep it open`); bind it to keep it open:

```text
$sub = $fava.subscribe({ kinds: 1, limit: 5 }).only_on_relays(["wss://relay.damus.io"]).start()
```

```text
  EOSE RECEIVED   Subscription  1 relay request                                      5 events

  ● relay.damus.io   active   EOSE ✓   [{"kinds":[1],"limit":5}]

  Events  newest first
  kind 1     4a30235a…345a1a22  4s ago   gm
```

The badge is where the relays stand (every request has EOSE, a relay closed one, recent checks
covered the relays, or none is open); a row per relay shows its REQ's state, EOSE, connection
error and the filters sent to it; the events are the ones `$sub.events` holds. `c` runs
`$sub.close()`, `s` runs `$sub.stop()`, `d` runs `drop($sub)`, and `o` on a relay row opens that
relay's chip. `drop($sub)` closes the REQs and ends the widget with its summary
(`$sub: dropped, 5 events, EOSE received, 1 relay request`).

```text
  1 OF 2 CONNECTED   Relay pool  2 relays · 1 failed                       2 REQs

  ● 127.0.0.1:54003   connected      1 REQ
  ✕ 127.0.0.1:9       failed         1 REQ    IO error: Connection refused (os error 61)

  CONNECTED   Relay  ws://127.0.0.1:54003                                   1 REQ

  [Overview]  NIP-11

  REQs  1 on the wire
  ● fava-1  active   EOSE ✓   1 holder   [{"kinds":[1]}]
```

`Tab` on the relay card shows the other tab:

```text
  CONNECTED   Relay  ws://127.0.0.1:54003                                   1 REQ

   Overview  [NIP-11]

  name         fava2-e2e-isolated
  description  Disposable loopback-only Fava2 E2E relay
  software     https://git.sr.ht/~gheartsfield/nostr-rs-relay
  version      0.8.12
  NIPs         1, 2, 9, 11, 12, 15, 16, 20, 22, 33, 40, 42
  limits       payment_required false
```

A widget belongs to a value type: the type's binding supplies it with
`TypeBinding::with_widget(widget)`, where `widget` implements `Widget` (its chip for the status
bar, its height, its drawing with `ratatui`, its selectable rows and their `Action` lines,
whether it is over, whether it ends when dropped, its summary, and optionally `tabs` that `Tab`
switches between).
A type that is not held in a `Live` but changes through `Live`s of its own, as `Relay` does, also
names those changes (`Widget::changes`), and a line whose value is of that type draws it too.
The cards are `fava_publications`' widget for `PublicationState`, `fava_relay_pools`' for
`RelayMap`, `fava_relay`'s for `Relay` and `fava`'s for `Subscription`. A type whose value owns a
resource the card must not keep open, as a `Subscription` closes its REQs when its last holder
drops, names the value the screen holds instead (`Widget::kept`).

## A module of the REPL's own

A function that is not fava's (`routing`, `fixture`) is a module built
with `Module::new`, `.function(..)` and `.with_type(..)`, listed in `modules/mod.rs`. A `Function`
states its Rust signature, its one doc line and its parameters (`params![("relay", "RelayUrl")]`),
and converts its arguments with the `Call` accessors (`call.relay_url(0)?`, `call.local_signer(0)?`,
`call.builder(2)?`). A function reaches the session without a global:
`call.event_cache()` is the cache the session's `Fava` was built with, and
`call.state::<T>()` a value the session's `configure(fava, state)` kept with `state.set(value)`, one
per type. A value of a type the module defines is an `AppObject`, whose methods are its
`TypeBinding`; `modules/feed/mod.rs`'s `FeedObject` is the example.

## Modules

A module is the bindings of one crate's public items, named by the crate's Rust name. A binding is
Rust that calls the item: one forward per function or method, converting the arguments and
rendering the result, so a change to fava's API breaks the forward when it compiles. No fava crate
knows the REPL. Every module is mounted, and every mounted module's types and functions are in scope
by their bare name from the first line: `EventBuilder::new()`, `LocalSigner::generate()`. `module::Item::f()` also works. A
name two modules export fails only where it is used, naming both: ``f is in a and b; write the
full path``. A module no one has is unreachable: ``no module or item is named
`fava_groups`; `help!()` lists the modules``. A value's methods are callable whatever crate its type
is from.

| Module | Bound |
| --- | --- |
| `fava` | `Fava` (`log_in`, `log_out`, `current_pubkey` (live), `query`, `subscribe`, `publish`, `sign`, `publication`, `stop_publication`, `relays`, `router`), `Filter` (`new`, `kinds`, `authors`; a field takes a value, a list or a `Live`), `SubscribeBuilder` (`on_relays`, `only_on_relays`, `use_relays`, `with_session`, `accepted_staleness`, `groupable`, `skip_cache`, `start`), `PublishBuilder` (the same relay settings, `start`), `QueryBuilder` (`only_on_relays`, `get`), `Subscription` (`heard`, `requests`, `close`, `stop`, its card) |
| `fava_signer_local` | `LocalSigner` (`generate`, `try_from`, `public_key`, `sign`, `private_key_bytes`) |
| `fava_event_builder` | `EventBuilder` (`new`, `try_from`, `from`, `reply`, the setters, `finalize`) |
| `fava_primitives` | `PublicKey` (`to_hex`), `Event` (`verify`, `compute_id`, `coordinate`) |
| `fava_nip19` | `encode`, `decode`, `Nip19` (`encode_event`, `encode_pubkey`, and the one-field values `Npub`, `Nsec`, `Note`, `Nrelay`; `Nprofile`, `Nevent` and `Naddr` as struct literals) |
| `fava_live` | `Live` (`snapshot`) |
| `fava_relay_pools` | `FavaRelayPools` (`relays`, `relay`), `RelayMap` (its card) |
| `fava_relay` | `Relay` (`connected`, `connect_error`, `subscriptions`, `nip11`, its card) |
| `fava_follows` | `follows` (a live set of keys), `FollowList` (`new`, `from`, `follow`, `unfollow`, `created_at`, `finalize`) |
| `fava_feed` | `Feed` (`new`, `events`, `relays`, `load_older`, its card; the REPL's own `seen_on` and `reveal`) |
| `fava_publications` | `PublicationState` (the `record` field, its card), `PublicationRecord` (the `id` and `event` fields, `is_terminal`, `accepted_relays`) |
| `fava_router_app`, `fava_router_outbox`, `fava_router_fallback` | `AppRouter` (`new`), `OutboxRouter`, `FallbackRouter` (`relays`, `add`, `remove`, `set`; `OutboxRouter` also `author_max_write_relays`, `set_author_max_write_relays`). `$fava.router("AppRouter")` (or `"OutboxRouter"`, `"FallbackRouter"`) gives the installed one |
| `routing` | `fava_router_app`, `fava_router_outbox`, `fava_router_fallback`: the routers the session's settings install (the flags, the config file or `setup!`), always in the order app, outbox, fallback; each installed one is a predefined `$app_router`, `$outbox_router` or `$fallback_router`, and `$fava.router("OutboxRouter")` gives the same handle. With no setting no router is installed |
| `fixture` | `seed`, `occurrences` |

Tab completes macro names at the start of a statement, `$` names, the methods and fields of `$x.` and the mounted modules and their items,
bare or after `Path::`. The prompt shows the current account (shortened
hexadecimal public key) or `fava`.

## Running

Interactive input is a terminal: a `ratatui` inline viewport under the shell's own scrollback with
emacs-style line editing (`ratatui-textarea`), multi-line statements, session history on Up and
Down, bracketed paste, and Tab, which completes and cycles a list of choices. Echoed commands,
results, help and errors stay in the terminal's scrollback after the program ends. Keys typed while
a command runs wait for the next prompt; Ctrl-C then ends the program. The viewport follows window
resizes and its own height changes; `e2e-terminal` drives it in the tests. Any other
input runs as a script: each statement is echoed as `> line`, results print on standard output, the
run stops at the first failing statement. No pty is involved. Every statement fails after 30
seconds.
