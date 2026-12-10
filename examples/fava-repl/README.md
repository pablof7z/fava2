# fava-repl

fava2's own API, evaluated at a prompt or from a script. A session reads like the fava code an app
writes: calls on fava's own types. Nothing in fava2 depends on this program. It proves fava2 works
end to end against real relays, and its showcases show what an app writes to do a thing.

```sh
tools/fava-repl                                  # a person types, after the init file
tools/fava-repl < some-script.fava               # a script runs, after the init file
tools/fava-repl -c work.fava                     # run this init file instead of the default one
tools/fava-repl -c /dev/null < some-script.fava  # run no init file: the script binds what it uses itself
tools/fava-repl --var indexer=wss://purplepag.es < script.fava   # $indexer is "wss://purplepag.es"
tools/fava-repl examples/fava-repl/showcase/relay-pool-states/relay-pool-states.fava   # run a file, then stay at the prompt
```

`tools/fava-repl` builds with `tools/bazelw run //examples/fava-repl:fava-repl` and runs the binary
in the directory you call it from, so relative paths and redirections mean what they say.

`fava-repl <file>` runs that file after the init file. At a terminal it runs before the first
prompt, with live widgets available; the first failure stops the file and leaves you at the
prompt. When standard output is not a terminal it runs exactly as the file piped on standard
input would. The runnable files are in [`showcase/`](showcase/).

Script statements are quiet by default. A trailing comment selects what that statement shows:

```fava
$time = cmd!("date")
print!("Starting test at ${time}") // output=true
$max = 1 // input=true
```

This prints the message and `> $max = 1`. `input` controls source echo; `output` controls text,
returned values and widgets. Either may be set to `true` or `false`, independently, and applies
only to that statement. Init files and files called through `run!` use the same quiet defaults;
each child statement's markings govern its rendering independently of the calling statement.
Interactive statements show both by default. Put the comment after the final line of a multiline
statement. Display comments are omitted from echoed source.

## The init file

`$fava` is an ordinary variable. The REPL defines none: an init file builds it with fava2's own
constructors, in the same language as the prompt, and the REPL runs that file before the first
input, at a terminal and in a script alike. It follows the script display rules above; a failure is
shown as `<file> line N: ..`. A terminal's prompt is `fava>` until `$fava` holds a `Fava` somebody is logged in on, and then the
shortened key.

The file is `$XDG_CONFIG_HOME/fava-repl/init.fava` (`~/.config/fava-repl/init.fava` without
`XDG_CONFIG_HOME`); `-c <path>` runs that file instead, and it has to exist. With neither, the REPL
runs the [`init.fava`](init.fava) it ships:

```
$event_cache = EventStore::new(MemoryStoreBackend::new(1000))
# $event_cache = EventStore::new(SqliteStoreBackend::open("/tmp/fava-repl.db"))
$app_router = AppRouter::build(["wss://relay.primal.net"])
$outbox_router = OutboxRouter::builder(["wss://purplepag.es"]).build()
$net = Network::new(WebSocketTransport::new())
$fava = Fava::builder(MemoryPublicationStore::new(), $event_cache, FavaRelayPools::builder($net)).routers([$app_router, $outbox_router]).build()
# $me = LocalSigner::try_from("nsec1...")
# $fava.log_in($me)
```

`$net` is a [`Network`](modules/network/README.md): the WebSocket transport with a switch.
`$net.offline()` closes every connection and fails every new one, `$net.online()` lets them through,
and its chip on the status bar shows which; it is how you play with fava's offline-first behavior.

There is no `if` and no list to push to: you choose by commenting a whole statement in or out
(`#` comments a whole statement, not a line inside brackets, so each choice is a statement of
its own). `FavaBuilder::routers` takes its routers, in the order listed, and each is moved into it;
`$fava.router("AppRouter")` reads an installed one.
Two `Fava`s can coexist, and they can share an event cache.

A failing statement prints `<file> line N: message` and skips the rest of the file. A terminal
stays at its prompt; a script exits 1 before it reads its first line. A statement that spans
lines is told by the line it starts on.

`--var <name>=<text>` (repeatable) binds `$name` to text before the init file runs; it is how a
script gets a relay, an indexer or a cache path without a hand-edited copy. The fixture launcher
fills the addresses of its relays in: `run-supervised.py --profile ordinary --relay-bin <relay> --
fava-repl -c /dev/null --var relay={relay}`. A value is checked where it is used. The showcases'
scripts open with `run!("showcase/<setup>")`, which binds their `$fava` (see the
[showcase README](showcase/README.md)), so they run after any init file; the test harness still
passes `-c /dev/null`.

## Modules and showcases

Two directories document what the REPL does with fava.

- [`modules/<crate>/`](modules/) is the code that gives the REPL one fava crate: the sugar on top of
  what the Rust API provides (widgets, collectors, names for functions). A directory module has a
  `README.md` that shows what the module adds to the REPL and, with short Rust samples, how an app
  uses that fava feature. Flat modules (`fava_relay_pools.rs`, the routers' `fava_router_app.rs` and
  `fava_router_fallback.rs`) are described in the README of the directory module they belong to.
- [`showcase/<slug>/`](showcase/) is a runnable script that shows one part of fava's behavior in
  detail (composition, reactive subscriptions, event building, REQ folding), checked by Bazel against
  real local relays. Its `README.md` says what the script shows and, at a high level, how that
  behavior works inside.

| Module README | Gives the REPL |
| --- | --- |
| [`presentation`](modules/presentation/README.md) | REPL-only styled inline and retained `PresentationWidget` cards. |
| [`fava`](modules/fava/README.md) | `Fava`, subscriptions and their card, composed queries. |
| [`fava_signer_local`](modules/fava_signer_local/README.md) | `LocalSigner`; sessions, backup and switching accounts. |
| [`fava_event_builder`](modules/fava_event_builder/README.md) | `EventBuilder`; notes, replies, comments, tagging, drafts, verification. |
| [`fava_nip19`](modules/fava_nip19/README.md) | `encode`, `decode`, `Nip19`; shareable links. |
| [`fava_follows`](modules/fava_follows/README.md) | `follows`, `FollowList`; editing a replaceable list. |
| [`fava_blossom`](modules/fava_blossom/README.md) | `blossom_servers`, `ServerList`, upload/download/list/delete, auth drafts, server-list & blob cards. |
| [`fava_napplets`](modules/fava_napplets/README.md) | `napplet`, `napplets`, `napplets_by`, `napplet_snapshots`, `napplet_lineage`, `NappletFilterExt`, `NappletManifest`, `NappletRef`, `NappletConvention`, live & static manifest cards. |
| [`fava_feed`](modules/fava_feed/README.md) | `Feed`, `load_older`, per-relay paging, the feed card. |
| [`fava_publications`](modules/fava_publications/README.md) | `PublicationState`; progress, retry, cancel, the publication card. |
| [`fava_relay`](modules/fava_relay/README.md) | `Relay`, `FavaRelayPools`; the pool, NIP-11, raw traffic, their cards. |
| [`fava_router_outbox`](modules/fava_router_outbox/README.md) | `OutboxRouter`, `AppRouter`, `FallbackRouter`; reads with no relay named. |
| [`network`](modules/network/README.md) | `Network`; a transport you take offline and back, for the offline-first behavior. The REPL's own: no fava crate has it. |

The scripts are listed in [`showcase/README.md`](showcase/README.md).
[`relays-traffic-folding`](showcase/relays-traffic-folding/) shows incremental backfill and REQ
consolidation through ordinary REPL statements.

`fava`, `fava_primitives` and `fava_live` (`modules/fava/`, `primitives.rs`, `live.rs`) are
what every showcase uses. A script that needs an event on a relay publishes it with `cmd!` and
`nak event ..` (see [Macros](#macros)).

NIP-29 groups, interactive AUTH and the group-dependent composed feed remain desired capabilities
whose implementations are absent, so no showcase claims them (`docs/specs/e2e-apps.md`).

An interactive session, with what it prints (script results selected with `// output=true` use
one JSON value per line; a terminal indents and colours values):

```text
$alice_signer = LocalSigner::generate()
$alice = $alice_signer.public_key()
# "3bf0…"
$draft = EventBuilder::new().kind(1).set_content("hello").tag_pubkey($alice)
$note = $alice_signer.sign($draft)
$note.verify()
# null
assert_eq!($note.pubkey, $alice)
```

The design is `docs/specs/e2e-apps.md` (A11, A13, A14, A48 to A52, A60, A66 to A87).

## The language

- **Statements.** A macro call `name!(..)`, or `[ $name = ] expression`. `#` starts a comment;
  a trailing `//` comment may contain `input=true`, `input=false`, `output=true` or `output=false`
  to choose that statement's display. A blank line does nothing. A `winnow` parser reads each
  statement; nothing after parsing re-reads text.
- **Expressions.** `Path::function(args)`, `$value.method(args)`, `$value.field`, `$value.0`,
  `$list.count`, and JSON literals whose members may be expressions (`[$alice, $bob]`,
  `{ authors: [$alice] }`). An object key is a name (`kinds`), `#` and a letter (`#e`) or a
  quoted string. There are no other bare words: text is a quoted string, so a relay is
  `"wss://a"`. The bare paths are a function named, not called, as an argument, which `flat_map`
  takes (`public_keys`), and a unit variant of `By`, which `sorted` takes (`By::Count`); there is
  no closure syntax.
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
- **`$fava`** is an ordinary variable: the init file binds it to a `Fava` built with
  `Fava::builder(..).build()`, and a statement may bind it again. A session starts with no name but the
  `$names` that `--var` bound. `drop($x)` ends a value.
- **Printing.** With output enabled, an expression statement prints its value. A call that returns `Ok(x)`
  gives `x`, `Err(e)` fails the line, `Some(x)` gives `x`, `None` and `()` give `null`.

## Values and ownership

A variable holds plain data or a value of a Rust type the bindings know. A binding renders its type
as one JSON value: an `Event` as its serialization, an `EventBuilder` as its seven fields (`id`,
`pubkey`, `created_at`, `kind`, `tags`, `content`, `sig`, unset ones `null`), a `PublicKey` as its
hex, alone or inside another value, a `LocalSigner` as its private key in hex (`LocalSigner::generate()`
prints the key it made; the variable still holds the `LocalSigner`), a `PublicationState` as its serialization
(`{ record, signing_error }`; a record's `id` is hex text, its `answers` an object keyed by relay URL
holding `{"Accepted": {"message"}}` or `{"Refused": {"message"}}`). `.name` reads the Rust value of a public field where the type has
one and the REPL binds the field's type (`$event.pubkey` is the `PublicKey`, so
`$event.pubkey.to_hex()` calls a method on it), else a field of the rendering (`$event.kind`).
A value exposes only the members its Rust type has: a `PublicKey` or a `LocalSigner` has no fields,
only methods (`$alice.to_hex()`, `$signer.public_key()`, `$signer.private_key_bytes()`). An NIP-19 text
comes from `fava_nip19`: `encode(Nip19::Npub($alice))`, `encode(Nip19::Nsec($signer.private_key_bytes()))`.
`assert_eq!` and interpolation show a key as hex (and a signer as its private key in hex), so
`assert_eq!($event.pubkey, $alice)` holds. Keys print sorted.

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
`ncryptsec1…`, which asks for one `Password:`. A number converts to a `u16` kind, `Timestamp` or
integer. Where a `Filter` is expected (`subscribe`, `query`), an object literal converts to the
live `Filter` field by field (`ids`, `authors`, `kinds`, `since`, `until`, `limit`, `#<letter>`):
`$fava.subscribe({ kinds: 1, authors: $fava.follows($fava.current_pubkey()) })` (a field takes a `LiveQuery` such as `$fava.follows(..)` too, and the subscription runs it). A field that takes a list also takes one value
(`kinds: 1` is `[1]`), and any `$variable` there keeps its value, a `Live` staying live. A list
mixes values, `Live`s and queries, and the field is their union:
`authors: [$fava.current_pubkey(), $pablo, $fava.follows($me)]`. A query also has
`.without(..)` and `.intersect(..)`, which take the same lists:
`$fava.follows($me).without($mutes)`. A bad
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
one by its Rust name and type (`kind: u16`), and fails in a script.

## Macros

`name!(..)` is the REPL's own, as Rust's `assert_eq!` and `println!` are Rust's. A macro takes its
arguments as unevaluated expressions and decides itself which to evaluate, and when. The macros are
always available. `$x ?? expr` is `$x` when it is bound and `expr` otherwise; its left is a bare
variable. `input!` and `ref!` are expressions. The other macros are statements of their own;
only `cmd!` and `run!` can be bound (`$x = assert!(..)` fails). A `!` call is never a fava method
(`$x.assert!(..)` fails).
No fava operation is a macro, and no statement starts with `/`.

| Macro | Effect |
| --- | --- |
| `print!(parts..)` | Prints text and `{text: value, color: "cyan"}` parts in order, then one newline. Colored parts accept text/scalars. It adds no spaces or JSON quotes. Colors use the terminal's named colors (`cyan`, `yellow`, `lightred`), `#RRGGBB`, or an indexed color written as text (`"42"`). Each part evaluates normally, including `${..}` interpolation. `print!()` prints a blank line. A terminal file run shows the colors; stdin-redirection script mode writes plain text. |
| `ref!($name.field)` | Captures an existing binding path. Presentation text follows its current value and native live changes; ordinary arguments capture values immediately. Calls and arbitrary expressions are errors. |
| `cmd!("..")`, `$x = cmd!("..")` | Runs the string with `sh -c` (stdin closed; the REPL's environment and directory) and gives its standard output, trimmed at the end: JSON when the whole output parses as JSON, text otherwise. The string interpolates `${..}` as every string does, without shell quoting. A non-zero exit ends the script, even under `$e = cmd!(..)`, with `` `cmd!` exited with status N: <stderr> ``; the stderr of a run that succeeds is dropped. A statement that runs past the 30 s deadline kills the process. A script that needs an event on a relay writes `$note = cmd!("nak event --sec ${signer} -k 1 -c 'hi' ${relay}")`; nak prints the signed event as JSON, so `$note.id` is its id. nak is the host's, found on `PATH`; it exits 0 when a relay rejects the event, so assert what the relay should now show. |
| `run!("name", args..)`, `$x = run!("name", args..)` | Runs the command `name.fava` on the current variables: the file in `$XDG_CONFIG_HOME/fava-repl/commands` (`~/.config/fava-repl/commands` without it), else the command of that name that ships in [`commands/`](commands/README.md); `profiles/alice` is `profiles/alice.fava`. Ordinary assignments stay, and `$1`, `$2`, ... (`${1}`, `${1.name}` in a string) are its arguments, `null` when left out and put back as the caller had them when it ends. A value that is not `Clone` moves into the call as it would into a function. The command's result is its last statement's value, when that is an expression, `cmd!` or `run!` (else `null`); its caller controls display of that returned value. Each statement has the 30 s deadline. A failure reads `<file> line N: ..`, nested calls included. |
| `hook!("on_exit", "name", args..)` | Captures the command name and positional argument values now, with the same argument and ownership rules as `run!`. Every registration is retained for the whole session. On EOF, a script failure, or Ctrl-C while a statement runs, the REPL attempts the commands once in registration order before closing its services. A command returning or a failed interactive statement leaves them registered. Cleanup errors are printed and the remaining hooks run; the original exit status stays. Ctrl-C at the prompt still clears input. Only `on_exit` is supported. Abrupt process death does not run hooks. |
| `pane!(title [, startup_or_options])`, `$p = pane!(..)` | Spawns an independent child `fava-repl` session and returns a `Pane` handle (`run`, `eval`, `set`, `get`, `focus`, `close`, `title`). At a terminal, opening a pane switches into fullscreen split-screen mode with the coordinator at the top and panes side by side below (tail-clipped, no per-pane scrollback). The second argument is a startup `.fava` path or `{ startup, init, color, vars }`. `$p.run(line)` animates typing the line into the pane with focus, pre-Enter, and settle pauses; `$p.eval(code)` runs statements quietly, bypassing any active mode. Nested `pane!` calls inside a child pane are rejected. |
| `assert_eq!(a, b)`, `assert_ne!(a, b)` | Fails unless the two values are (not) equal. Both compare as the JSON they print, so `assert_eq!(1, 1)` holds and `assert_eq!("1", 1)` does not. A missing variable, field or index is an error. |
| `assert!(<expression>)`, `assert!(a == b)`, `assert!(a != b)` | Fails unless the expression evaluates to `true`; the comparison forms are `assert_eq!` and `assert_ne!`. |
| `wait!(a == b)`, `wait!(a != b)` | Evaluates the comparison as `assert!` does. While it fails, waits for a change of any live value the evaluation read (a `Live`, or a subscription's `events`) and evaluates again. Fails when every live value it waits on has closed, when the evaluation read none (`nothing in this line can change`), or at the 30 s deadline, showing the last value it found. |
| `input!("question")`, `input!("question", [[label, value], ..])` | An expression, not a statement: `$x = input!("Name")`. At a terminal it asks one line, the question as the prompt. With options it first lists their labels, numbered; a number or an exact label picks that option's value, and anything else typed is the answer as text. With no options, Enter returns empty text; `print!(input!("Press enter to continue"))` pauses without a JSON echo. An empty answer with options, or cancellation, fails. In a script with nobody to ask it fails. `$relay = $relay ?? input!("Relay", [["Damus relay", "wss://relay.damus.io"]])` asks only when `$relay` is not bound (not by `--var relay=..`, not earlier). The bundled command [`relay`](commands/README.md#relay) is that line: `run!("relay")`. |
| `help!()`, `help!(path)`, `help!($x)` | Lists the forms and mounted modules; an item's functions; a value's methods and fields, with their Rust signatures and doc lines. |

A macro with the wrong number or shape of arguments is a parse error naming its form; a macro never
asks for a missing argument.

Use `print!` to explain a showcase as it runs:

```text
print!("Here we will start a subscription as ", {text: "Alice", color: "cyan"}, " and publish as ", {text: "Bob", color: "yellow"}, ".")
```

The [account publication showcase](showcase/account-publish/account-publish.fava) uses colored narration
between signing, publishing and reading the event back.

## Live values and subscriptions

A `Live<T>` (`Subscription::requests()`, `Fava::publication(id)`, `Relay::nip11()`,
`FavaRelayPools::relays()`) is its current `T`: a statement that is one prints it, `.name` reads a
field of it, and `$live.snapshot()` is the `T` as it is now. A variable bound to one keeps the
`Live`, so reading it again shows the new value. `wait!` is how a script waits for one.

`$fava.subscribe(filters)` is Rust's `subscribe(..)` builder, with the relay settings
`.on_relays([..])`, `.only_on_relays([..])` and `.use_relays(bool)`, `.with_session(..)`,
`.accepted_staleness(seconds)`, `.groupable(bool)`, `.close_on_eose()` and `.start()`. `$fava.publish(draft)` takes an
`EventBuilder` or a `FollowList`, which `.start()` finalizes as the session, or an `Event`,
published as it is; it takes the same relay settings and `.with_session(..)`, and `$fava.query(filters)` takes `.only_on_relays([..])`.
A statement whose value is a query runs it: `$fava.query({ kinds: 1 })` shows the known events and
`$events = $fava.query($f)` binds them. `.get()` does the same, as in Rust. There is no relay default: a relay is chained on each, or routers choose it,
and an `AppRouter` listed in `FavaBuilder::routers` adds its relays to every one ([`fava_router_outbox`](modules/fava_router_outbox/README.md)). The REPL has no closures, so the callbacks are the collector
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

[`PresentationWidget`](modules/presentation/README.md) provides a styled text card. A selected
unassigned result prints one detached card in the transcript; an assigned value uses the
ordinary widget controls. `ref!` parts update the retained card automatically:

```text
$a = 1
$demo = PresentationWidget::new("Current value\n", "a = ", {text: ref!($a), color: "cyan"}) // output=true
/expand $demo
$a = 2
```

At a terminal, a line with output enabled that binds a variable to a value with a widget
(a `Live` holding a type with one, or a `Relay`) puts a chip for it on a status bar under the prompt, in place of the
value's JSON. A line that binds nothing registers no widget. The chip is one line of glyphs and
numbers that follows the value while you type other lines; the variable's name shows only while
the chip is focused:

```text
$p = $fava.publication($fava.publish(EventBuilder::new().kind(1).set_content("hello")).with_session($k).only_on_relays(["ws://127.0.0.1:9"]).start())
$sub = $fava.subscribe({ kinds: 1, limit: 5 }).only_on_relays(["ws://127.0.0.1:9"]).start()
$pool = $fava.pool().relays()
```

```text
fava>
 ⠹ 0/1   ◐ ↓0   ✕ 1
⌥↓ status bar
```

| widget | chip | meaning |
|---|---|---|
| publication | `⠹ 1/2`, `✓ 2/2`, `◑ 1/2`, `✕ 0/2`, `■ 0/2`, `✎` | spinner while sending with relays answered over targets; delivered, partly delivered, refused, stopped (accepted or answered over targets); awaiting a signature |
| subscription | `◐ ↓37` | `◐◓◑◒` waiting for EOSE, `●` EOSE received, `✕` a relay closed its request, `○` no relay requests; events collected |
| relay | `● damus.io ⇄2` | `●` connected, `◌` connecting, `✕` retrying after a failed attempt, `○` disconnected; host; REQs on the wire |
| relay pool | `● 3 ◌ 1 ✕ 1 ○ 2` | relays by connection state: connected (green), connecting (amber), retrying (red), disconnected (dim); a state with no relay is left out; `no relays` when the pool is empty. The shipped `init.fava` binds `$pool` and hides its chip; `/collapse $pool` shows it |
| traffic | `⇅14` | captured observations; open the card to inspect their ordered raw text |
| started query | `● {12}` | a `ValueSubscription`: `◐◓◑◒` waiting for EOSE, `●` EOSE received, `○` no relay requests; how many values |
| hashtag ranking | `#170` | a `TagMapWidget`: how many hashtags it ranks |
| profile | `◌ npub1…`, `● Alice` | `Fava::profile(key)` (`◌` waiting for kind 0, `●` loaded with name or short npub) or a static `Profile` value |
| blossom servers | `◌ npub1…`, `● host +N`, `● 0 servers` | `Fava::blossom_servers(author).start().live()` (`◌` waiting for kind 10063, `●` loaded with primary host and remaining count) or a static `ServerList` value |
| napplets | `◐ 0 napplets`, `● Title`, `● N napplets` | `NappletWidget::new($started)` (live manifest/catalog widget) or a static `NappletManifest` value |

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

`/hide $p` takes a widget off the status bar entirely; `/collapse $p` puts it on the bar as a chip
and `/expand $p` as a chip with its card. A value bound quietly gets its widget when first shown
with `/collapse` or `/expand`. Without a terminal, `/hide $p` accepts a bound variable and does
nothing; `/collapse` and `/expand` remain terminal-only. Results selected for output print as JSON
without the terminal screen.

The relay pool's relays (`$pool = $fava.pool().relays()`) are a card with a row per relay:
connected, connecting, retrying with the connection error, or disconnected, and its REQ count. `o` on a row
runs `$relay_relay_example = $fava.pool().relay("wss://relay.example")`, whose `Relay` has
its own chip and card: the connection and each REQ with its id, state, EOSE, holders and filters on the Overview tab,
and the NIP-11 document once fetched on the NIP-11 tab (`Tab` on the selected card switches tabs;
expanding the card fetches the document). Neither ends, so each
stays on the bar until you remove it; `x hide` on a card removes it from the bar.

Raw traffic uses the same widget controls. `$traffic = TrafficLog::new($relay)` starts capturing
that relay's raw messages, on its current connection and on every reconnect, and creates a chip
with its captured count.
Successful local write notifications add no row or count; send-failure diagnostics remain.
`/expand $traffic`
expands the live traffic card; `/collapse $traffic` collapses it to its chip and `/hide $traffic` removes it. The card is a fixed 12 frames tall, one line per frame, parsed for display
(`0004 ← fava-2 EVENT kind:1 3f9a1c07 "gm"`, `→ REQ fava-2 {…}`, `← NOTICE …`) under a header that names the relay once; a
frame that does not parse shows raw. Select the expanded widget to change page with
PageUp/PageDown, reach the beginning with Home, or follow arrivals with End; the header shows the
range and page. `/` starts a live fuzzy filter over the row and raw text (Enter keeps it, Esc
clears it); Up selects a frame and Enter prints its exact text.
`$traffic.entries` reads the entire ordered history as exact raw text; `$traffic.stop()` awaits callback removal
and leaves the card and history available.
[`fava_relay`](modules/fava_relay/README.md#watch-raw-traffic) and
[`relays-traffic-folding`](showcase/relays-traffic-folding/) walk through the complete scenario.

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
  1 OF 2 CONNECTED   Relay pool  2 relays · 0 connecting · 1 retrying · 0 disconnected   2 REQs

  ● 127.0.0.1:54003   connected      1 REQ
  ✕ 127.0.0.1:9       retrying       1 REQ    IO error: Connection refused (os error 61)

  CONNECTED   Relay  ws://127.0.0.1:54003                                   1 REQ

  [Overview]  NIP-11

  REQs  1 on the wire
  ● fava-1  active   EOSE ✓   1 holder   [{"kinds":[1]}]
```

`Tab` on the relay card shows the other tab:

```text
  CONNECTED   Relay  ws://127.0.0.1:54003                                   1 REQ

   Overview  [NIP-11]

  name         fava-local-relay
  software     fava-relay-server
  version      0.1.0
  NIPs         1, 9, 11, 40
```

A widget belongs to a value type: the type's binding supplies it with
`TypeBinding::with_widget(widget)`, where `widget` implements `Widget` (its chip for the status
bar, its height, its drawing with `ratatui`, its selectable rows and their `Action` lines,
whether it is over, whether it ends when dropped, its summary, and optionally `tabs` that `Tab`
switches between).
A widget with local navigation handles keys through `Widget::key`; the screen forwards input
to the selected expanded widget. Its view state belongs to the widget.
A type that is not held in a `Live` but changes through `Live`s of its own, as `Relay` does, also
names those changes (`Widget::changes`), and a line whose value is of that type draws it too.
`PublicationState`, `RelayList`, `Relay`, `Subscription`, `ValueSubscription`, `Feed`,
`TrafficLog`, `TagMapWidget` and `Profile` (including live `Fava::profile`) each bind their own card. A type whose value owns a resource the card must not keep open, such as a `Subscription`
whose last holder closes its REQs, names the value the screen holds instead (`Widget::kept`).

## A module of the REPL's own

A function that is not fava's is a module built
with `Module::new`, `.function(..)` and `.with_type(..)`, listed in `modules/mod.rs`. A `Function`
states its Rust signature, its one doc line and its parameters (`params![("relay", "RelayUrl")]`),
and converts its arguments with the `Call` accessors (`call.relay_url(0)?`, `call.event(1)?`,
`call.public_key(2)?`). The session has no state a function can reach: a function that needs the
`Fava` or the event cache takes it as an argument. A value of a
type the module defines is an `AppObject`, whose methods are its `TypeBinding`;
`modules/fava_feed/mod.rs`'s `FeedObject` is the example, and `modules/objects.rs` defines the values
`Fava::builder` is built from the same way.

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
| `fava` | `Fava` (`builder`, `log_in`, `log_out`, `current_pubkey` (live), `query`, `subscribe`, `publish`, `sign`, `publication`, `stop_publication`, `relays`, `router`), `FavaBuilder` (`routers`, `recent_check_capacity`, `build`), `PreparedRouter` (what a router's `build` returns; `FavaBuilder::routers` moves it), `Filter` (`new`, `kinds`, `authors`; a field takes a value, a list, a `Live` or a `LiveQuery`), `LiveQuery` (`on_relays`, `only_on_relays`, `use_relays`, `with_session`, `skip_cache`, `union`, `start`, `sorted`, `without`, `intersect`), `SortedQuery` (`on_relays`, `only_on_relays`, `use_relays`, `with_session`, `skip_cache`, `start`), `LatestQuery` (`on_relays`, `only_on_relays`, `use_relays`, `with_session`, `skip_cache`, `close_on_eose`, `accepted_staleness`, `without_accepted_staleness`, `groupable`, `start`), `LatestSubscription` (`live`, `requests`, `backfill`, `close`, `stop`), `By` (`Count`, `Newest`, `Oldest`: named, not called), `ValueSubscription` (`live`, `set`, `requests`, `close`, `stop`, its card; a sorted one's `live` is a list of `{ value, events, newest, oldest }` and its `set` is the values alone, the one a filter field takes), `SubscribeBuilder` (`flat_map`, `on_relays`, `only_on_relays`, `use_relays`, `with_session`, `accepted_staleness`, `groupable`, `close_on_eose`, `skip_cache`, `start`), `PublishBuilder` (the same relay settings, `start`), `QueryBuilder` (`only_on_relays`, `get`), `Subscription` (`heard`, `requests`, `close`, `stop`, its card), and the REPL's own `TagMapWidget` (`new($tags)`: a query of hashtags started sorted by `By::Count`, drawn as a ranking card) and `Transcript` (`new($fava, $messages)`: a live mode transcript that resolves authors reactively from kind 0 profiles) |
| `pane` | `Pane` (`run`, `eval`, `set`, `get`, `focus`, `close`, `title`), returned by `pane!()` for fullscreen split-screen showcases |
| `fava_signer_local` | `LocalSigner` (`generate`, `try_from`, `public_key`, `sign`, `private_key_bytes`) |
| `fava_event_builder` | `EventBuilder` (`new`, `try_from`, `from`, `reply`, the setters, `finalize`) |
| `fava_primitives` | `PublicKey` (`to_hex`), `Event` (`verify`, `compute_id`, `coordinate`), and the functions `ids`, `authors`, `event_ids`, `public_keys`, `identifier` (to name, not call, for `flat_map`) |
| `fava_nip19` | `encode`, `decode`, `Nip19` (`encode_event`, `encode_pubkey`, and the one-field values `Npub`, `Nsec`, `Note`, `Nrelay`; `Nprofile`, `Nevent` and `Naddr` as struct literals) |
| `fava_live` | `Live` (`snapshot`) |
| `fava_relay_pools` | `FavaRelayPools` (`builder(transport)`, `relays`, `relay`), `FavaRelayPoolsBuilder` (`req_debounce` in seconds, fractions allowed), `RelayList` (its card) |
| `fava_relay` | `Relay` (`connection`, `connect_error`, `authentication`, `subscriptions`, `nip11`, its card) |
| `fava_follows` | `Fava::follows` (`$fava.follows(authors)`, a `LiveQuery` of keys), `followed_keys` (named for `flat_map`), `FollowList` (`new`, `from`, `follow`, `unfollow`, `created_at`; `$fava.publish` takes it) |
| `fava_profile` | `Fava::profile` (`$fava.profile(key)`, a lazy `LatestQuery<Profile>` whose `.start().live()` is a `Live<Option<Profile>>` with its live card), `Fava::profile_for_edit`, `Profile` (`new`, `from`, `name_to_show`, `name`, `display_name`, `about`, `picture`, `banner`, `website`, `nip05`, `lud16`, `get`, `set_name`, `set_display_name`, `set_about`, `set_picture`, `set_banner`, `set_website`, `set_nip05`, `set_lud16`, `set`, `set_fields`, `pubkey`, `created_at`, its card; `$fava.publish` takes it) |
| `fava_blossom` | `Fava::blossom_servers` (a lazy `LatestQuery<ServerList>` whose `.start().live()` is a `Live<Option<ServerList>>` with its live card), `Fava::blossom_upload`, `Fava::blossom_download`, `Fava::blossom_list`, `Fava::blossom_delete`, `auth_event`, `ServerUrl`, `BlobHash`, `BlossomUrl`, `ServerList` (its card; `$fava.publish` takes it), `AuthAction`, `UploadSource`, `UploadBuilder`, `DownloadBuilder`, `DownloadStream`, `DownloadChunk`, `ListBuilder`, `DeleteBuilder`, `BlobDescriptor`, `Bytes`, `CancellationToken`, and REPL-only `blob_card`, `blob_list_card`, `server_list_card`, `download_to_file` |
| `fava_napplets` | `Fava::napplet`, `Fava::napplets`, `Fava::napplets_by`, `Fava::napplet_snapshots`, `Fava::napplet_lineage`, `Filter::{archetypes, intents, required_capabilities, optional_capabilities}`, `napplets_filter`, `manifest_filter`, `snapshots_of_filter`, `lineage_of_filter`, `NappletKind`, `NappletRef`, `NappletConvention`, `NappletManifest` (with its static card), and REPL-only `NappletWidget`, `parse_napplet_target`, `parse_capabilities`, `format_capabilities`, `latest_napplet`, `await_napplet`, `await_napplets`, `napplet_card`, `napplet_check_card`, `napplet_list_card` |
| `fava_feed` | `Feed` (`new`, `events`, `relays`, `load_older`, its card; the REPL's own `reveal`) |
| `fava_publications` | `PublicationState` (the `record` field, its card), `PublicationRecord` (the `id` and `event` fields, `is_terminal`, `accepted_relays`) |
| `fava_router_app`, `fava_router_outbox`, `fava_router_fallback` | `AppRouter::build(relays)`, `OutboxRouter::builder(indexers)` (`OutboxRouterBuilder` with `author_max_write_relays`, `build`) and `FallbackRouter::build(relays)`, each producing a `PreparedRouter` that `FavaBuilder::routers` moves in, in the order listed; on each installed router `relays`, `add`, `remove`, `set`; `OutboxRouter` also `author_max_write_relays`, `set_author_max_write_relays`. `$fava.router("AppRouter")` (or `"OutboxRouter"`, `"FallbackRouter"`) gives the installed one |
| `fava_event_store`, `fava_event_store_memory`, `fava_event_store_sqlite`, `fava_transport_websocket`, `fava_publications_store_memory` | `EventStore::new(backend)`, `MemoryStoreBackend::new(capacity)`, `SqliteStoreBackend::open(path)`, `WebSocketTransport::new()`, `MemoryPublicationStore::new()`: what `Fava::builder` is built from, with `FavaRelayPools::builder(transport)` |

Tab completes macro names at the start of a statement, `$` names, the methods and fields of `$x.` and the mounted modules and their items,
bare or after `Path::`. The prompt shows the current account (shortened
hexadecimal public key) or `fava`.

## Interactive clients

A startup showcase can register its own slash commands. Put
`command!("join", "join.fava", "Join a group and select it for chat.")` in the startup
script. The handler path is relative to the declaring file. The description is optional.
At the normal prompt, `/help` shows the loaded client's commands and the shared `/dump` command.
Tab completes the command names. Shared names remain reserved.

The [showcase preset](commands/README.md) registers `/profile` at interactive startup.
The command uses the session's current account and relay routes. It opens an edit form
or accepts fields such as `/profile name="My Name"`.

At the normal prompt, `/invite $alice` passes the typed value of `$alice` as `$1` to the
handler. Bare or double-quoted words pass text. Handlers use the same evaluator and scope as
`run!`. Use `// output=true` to show an intentional result from a handler statement.

Handlers can use `command::usage("/join <group-id> [invite-code]", [$1], $3)` to show
usage when a required argument is missing or an extra argument is present.
`command::required($relay, "Select a relay with /connect first.")` reports a missing
prerequisite.

A handler can call `mode!` with a prompt, a handler file, captured arguments, an attached view
and an exit line. In the mode, Enter submits the current line as text. The line handler receives
that text as `$1`, followed by the captured arguments. An attached live transcript updates
while you type. Enter the exit line to restore the ordinary prompt and close the mode's
subscription. Chat's line handler sends the message without echoing its return value.

See the [NIP-29 chat showcase](showcase/simple-groups-chat/README.md) for the single-client
walkthrough, and the [split-screen NIP-29 showcase](showcase/simple-groups-split/README.md) for a
coordinator driving Alice and Bob side by side via `pane!()`. In split-screen mode, `Ctrl+O` or
`Alt+Left`/`Alt+Right` switches focus between the coordinator and child panes, `Alt+Down` enters
the focused pane's status bar, and leading `/command` tokens highlight in a distinct accent color
in both live input and echoed lines.

## Saving a transcript

Use `/dump` to save this run's displayed inputs and outputs to `fava-repl-dump.txt` in the
working directory. Use `/dump "session notes.txt"` to choose another path. Saving replaces any
existing file at that path. The file preserves the text and line breaks before terminal wrapping.
It includes echoed startup statements and printed output from every pane, with the same echo and
output settings as the console. The command works at ordinary and custom command prompts, in
showcases, and in scripts.

## Running

Interactive input is a terminal: a `ratatui` inline viewport under the shell's own scrollback with
emacs-style line editing (`ratatui-textarea`), multi-line statements, bracketed paste, and Tab,
which completes and cycles a list of choices. Up/Down walk prompt history across sessions.
Ctrl+R opens regex search. Up and Down choose a match. Right clears the query and jumps to
the match in the full history. Left restores the query and the original highlight.
With an empty query, Space toggles a command. The `Commands` list below history shows selected
commands in the order they were added. Enter runs that list in order or loads the highlighted command for
editing when the list is empty. Esc and Ctrl-C return to your draft.

The history picker shows the session beside each command when it has a recorded session. A
session label includes its UTC start time and an identifier. If the session started with a
showcase, the label shows its filename without the `.fava` extension. Sessions with the same
showcase as the current session use an accent color.

History is saved in `$XDG_STATE_HOME/fava-repl/history.jsonl` or
`~/.local/state/fava-repl/history.jsonl`. Only normal prompt commands are saved. Valid
statements marked `// input=false` stay in the current session. Echoed commands,
results, help and errors stay in the terminal's scrollback after the program ends. Keys typed while
a command runs wait for the next prompt; Ctrl-C then ends the program. The viewport follows window
resizes and its own height changes. Other input runs as a script, with display selected by each
statement's comments and execution stopping at the first failure. No pty is involved. Every
statement fails after 30 seconds of execution.
