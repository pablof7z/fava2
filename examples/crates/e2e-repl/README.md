# e2e-repl

The command engine every fava2 end-to-end example app shares. A person types command lines and a
script feeds the same lines; both run through the same grammar, the same `Fava`, and the same
rendering. Nothing in fava2 depends on this crate: an app opts in by giving it one `clap`
`Subcommand` enum and calling `run`.

```text
# a comment
$bob = /key generate
$me = /account add-signer $bob.private_key
/expect $me.pubkey == $bob.public_key
/expect $me.npub == $bob.npub
```

## Behaviour

- **Lines.** `/command words`, `$name = /command words`, the edits `$object.field = <value>` and
  `$object.field << <value>` (see References and edits), `#` comments, blank lines. A `winnow`
  parser reads each statement (`docs/specs/e2e-apps.md`, A11). A string in double quotes keeps its
  spaces and line breaks and decodes JSON's escapes plus `\$`; any other escape is an error. It
  interpolates `${name.field}`: text as it is, anything else as one line of JSON; a bare `$`
  inside it is text, so `"$x"` is the literal text `$x`. A `{` or `[` argument is a JSON object
  or array, whose strings interpolate too, and reaches the command as compact JSON with its keys
  sorted. An argument ends at whitespace, so `"a"b` and `{}x` are errors. A string, object or
  array left open, or a trailing `\`, continues on the next line: the terminal's validator asks
  the parser, and a script joins lines while it is unfinished. An error points at the line the
  statement starts on. `$` is special only at the very start of a
  whole unquoted word: `$name(.field|.N)*` reads a bound variable, `$env.NAME` reads an
  environment variable (erroring if it isn't set; `$env` itself can never be the target of a `=`
  binding). A `$` anywhere else in an unquoted word (`a$l`, `-$l`, a reference with a malformed
  trailing segment) is left as ordinary literal text, not an error. A well-formed reference does
  fail the line, though: resolving to an unbound name, a missing field, or a value that is itself
  a `Record`/`List` rather than a scalar (`Null` resolves to the text `null`) all fail it.
  A line that is only one reference (`$bob`, `$bob.public_key`, `$env.NAME`) prints the value it
  names, a record or list as any result prints, a scalar as a scalar.
- **Modes.** A terminal runs interactively: line editing and session history (`reedline`), Tab
  completes command names and flags from the app's own `clap` tree and `$` references from the
  bound variables (`$bo` completes `$bob.`, then Tab lists its fields and list positions), and a missing required argument
  is asked for instead of failing the line. Any other input (a pipe, a file) runs as a script: each
  command line is echoed as `> line` before it runs, a missing argument fails the line immediately,
  and the run stops at the first failure with `line N: message` on stderr and exit status 1.
- **Results.** A script's result is one JSON value on one line on stdout: public keys render as
  64-character lowercase hex, as do private keys and event ids. Fields named `npub` and `nsec`
  contain Bech32 public and private keys. A failure names the fava2 error's `Debug` form
  (`CommandError::from_error`) unless the command built its own message. At a terminal only, results
  are indented and coloured and errors are printed in red.
- **Built-ins**, mounted beside an app's own commands: `/expect <actual> == <expected>` and
  `/expect <actual> != <expected>` fail unless the comparison holds and otherwise return the actual
  value; `/inspect $reference` prints a frozen copy of what a reference shows now; `/help` (clap's
  own) prints the command tree at the current position and the line forms.
- **Expected failures.** `$e = /command` binds `{ error: true, message }` and the script goes on
  when the app command's own `run` fails; check it with `/expect $e.error == true` and
  `/expect $e.message == "<exact message>"`. An edit is captured the same way,
  `$e = $event.kind = "one"`, when the object's module rejects it. Failures before the command or
  edit reaches its owner (unknown command, bad or missing arguments, an unbound `$ref`, a
  grammar error, the deadline) end the script, as does `$e = /expect ...`. A success has no
  `error` field.
- **Counts.** `.count` after a list is its length: `/expect $x.pending.count == 0`.
- **Deadline.** Every command — built-in or the app's own — is cancelled and fails naming the
  deadline if it has not finished within 30 seconds. Time a command spends waiting for a
  password (see Passwords) does not count, and counts for no other command.
- **Session state.** `Session::state::<T>()` is one app-chosen `T: Default` value kept across
  lines (a live composition, an accumulator), made with `Default` the first time it's asked for.

`/key generate` returns `{ private_key, public_key, nsec, npub }`. `/account add-signer` accepts
a private key as hex, nsec or a password-protected `ncryptsec1` string, and `/account new` makes a
key; both return the account, which reads as `{ npub, pubkey }`, where `pubkey` is hex.

## Passwords

An `ncryptsec1` argument (the prefix in any letter case) makes `/account add-signer` ask once for
a password at a terminal:

```text
/account add-signer ncryptsec1qgg9947rlpvqu7…
Password: *****
```

Each typed character shows as `*`; Backspace erases one, Enter accepts, and Ctrl-C or Ctrl-D
cancels the command with `password entry cancelled`. The password is taken verbatim: the line
grammar does not read it, so `$` and `${}` interpolation, JSON and continuation do not apply, and
it never enters history or completion. The password is asked
before the string is checked. A wrong password fails with `password is wrong or ncryptsec was
modified`, and a malformed string fails with its own decryption message; neither attaches an
account.

A script has no terminal to ask, so an `ncryptsec1` line fails with `a password is needed but this
input cannot ask for one`. As with any command failure, `$e = /account add-signer ncryptsec1…`
captures it and the script goes on; the next line runs as a command, never as the password.

## References and edits

A command returns a `Binding`: an `Output` snapshot that never changes, or a reference to an
object. An account is an object owned by `fava-accounts`; any other object lives in a module's
own state in the `Session`. Binding a reference binds the object, not a copy.

```text
$alice = /account new            # a reference to the account
$event1 = /event new             # a reference to an event
$event1.kind = 1                 # prints 1, the value assigned
$before = /inspect $event1       # a snapshot
$event1.content = "changed"
/expect $before.content == ""    # the snapshot is frozen
/expect $event1.content == changed   # the reference reads the current state
$same = $event1                  # an alias of the same event
```

- **Reading.** `$x`, `$x.field` and `$x.field.N` print or compare an object's current state.
  A line of one reference to an object prints that state. `/inspect $x` copies it.
- **Assigning and appending.** `$x.field = <value>` replaces one top-level field of an object and
  `$x.field << <value>` appends one item to its list. Everything after the operator is one JSON
  value or one complete `$` reference, not words: `$x.content = "two  spaces"`,
  `$x.tags << ["client", "repl"]`, `$x.kind = null`. A quoted `"$alice"` is the JSON string
  `$alice`. A reference to a snapshot supplies its value as JSON. A reference to an account or
  object reaches the module typed, and the module decides what it means or refuses it. The
  object's module rejects an edit that does not fit its fields and changes nothing.
- **Edit results.** A successful assignment yields the value assigned: `$x.kind = 1` prints `1`,
  and `$k = $x.kind = 1` binds the snapshot `1`. When the operand is a reference to an account or
  object, the result is that reference. An operand a snapshot cannot hold (a negative or
  fractional number) fails the assignment before the module sees it, and `$e = $x.field = -1`
  captures that failure like a module's rejection. Appending yields the edited
  object, printed in its current state.
- **References as arguments.** Plain command words resolve references to text: an account becomes
  its hexadecimal public key, an object an encoding only `parse_object` accepts, so a typed word
  never names an object. A quoted string is text, never a reference. In an interactive prompt a reply that
  is a whole reference is read like a typed one; any other reply, JSON included, stays one
  argument.
- **Lifetime.** Objects live until the session ends. Rebinding a variable changes only that
  binding.

## Building an app

An app defines one `#[derive(Subcommand)]` enum whose variants are the shared commands it mounts
(any of `KeyCommand`, `AccountCommand`, `EventCommand`, `ScopeCommand`, `SubscribeCommand`,
`WaitCommand`, `CloseCommand`) plus its own, implements
`Commands::run` by delegating each shared variant to that command's own `run(session)` and
handling its own variants directly, then calls `run::<App>()` from `main`. `Commands::run`
returns a `Binding`: what that line should print and (if the line was `$x = ...`) bind. An
ordinary result is `output.into()`, a snapshot; an object is an `ObjectRef` (see Objects).
The shared modules define `/event new|from|reply|sign|validate`, `/account` and `/inspect`, so an app mounts
them instead of defining its own. The `account` app still defines its own `/publish` (which takes
an event object), and `replaceable-update` and `relay-query-routing-explorer` their own `/event publish`, pending
consolidation into the shared modules.

```rust
use clap::Subcommand;
use e2e_repl::{
    AccountCommand, Binding, CommandError, Commands, EventCommand, KeyCommand, Session,
};

#[derive(Subcommand)]
enum App {
    #[command(subcommand)]
    Key(KeyCommand),
    #[command(subcommand)]
    Account(AccountCommand),
    #[command(subcommand)]
    Event(EventCommand),
    /// Returns its argument unchanged.
    Echo { text: String },
}

impl Commands for App {
    async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Event(command) => command.run(session).await,
            Self::Echo { text } => Ok(e2e_repl::Output::from(text).into()),
        }
    }
}

fn main() -> std::process::ExitCode {
    e2e_repl::run::<App>()
}
```

`Session::new` fixes two things itself, for every app: the publication store is always a fresh,
volatile `MemoryPublicationStore` (see `e2e-support`'s README; nothing survives the session), and
the transport is always a real `WebSocketTransport` (actual network connections, no fake
transport option). Neither is configurable. Two further `Commands` methods customize what's built
around those two fixed choices, both optional and distinct from each other:
`Commands::event_cache() -> Result<Arc<dyn EventCache>, _>` is called *before*
construction and supplies the required cache `Fava::new` is built with (default: a memory LRU
holding up to 1,000 event and metadata entries); `Commands::configure(fava: Fava, state: &mut States) -> Result<Fava, _>` runs *after*, on the already-fully-
built `Fava` — installing routers (`install_routers(&fava, state)`, or `fava.routing().install(..)`) is the common case; `state` is the session state the
app's commands later reach through `Session::state` — and so
can't replace the publication store, the transport, or the cache `event_cache` already chose; it
defaults to returning the `Fava` unchanged. See
`examples/e2e/relay-query-routing-explorer/src/main.rs` for a real app using both, routing through
`fava-router-outbox` and `fava-router-fallback` and opening a SQLite-backed cache.

## Shared commands

- `KeyCommand::Generate` — a disposable key pair: `{ private_key, public_key, nsec, npub }`,
  with hexadecimal keys and their explicitly named Bech32 encodings.
- `AccountCommand` — backed by the session's `Fava::accounts()`: `New` generates a key, attaches
  it as a local signer and returns the account; `AddSigner { private_key }` attaches a local
  private key (hex, nsec or `ncryptsec1`, which asks for a password) as a signer and returns the
  account (it reads as `{ npub, pubkey }`);
  `Select { public_key }` selects a known account as the current account, which signing does not
  use, and returns `{ public_key }`. `New` and `AddSigner` select nothing.
- `EventCommand` — `/event new`, `/event from <json-text>`, `/event reply <event>`, `/event sign <event> [account]` and
  `/event validate <event>`. Events are objects (see Objects). Signing with an account finalizes a
  draft for it, stores the finalized event, signs through a scope that selects only that account,
  and replaces the stored event on success; an error or the deadline leaves the finalized event
  for a retry. Without an account the command signs through `fava.default()`: its account
  (`Scoped::account()`) finalizes a draft and signs. With no default account, a finished event
  fails with `NoAccount` and a draft fails before it is finalized and stays as it was. No REPL
  command sets the default scope's account; an app may in `Commands::configure`. The signer, not
  the REPL, rejects an event authored by another key. Validating calls `Event::verify` and changes nothing: it returns the event, or fails with
  `Id`, `Unsigned` or `Signature`; a draft fails because it is not an event. Appending an account
  to a draft's `tags` (`$draft.tags << $alice`) calls `EventBuilder::tag_pubkey` and appending a
  finished event (`$draft.tags << $note`) calls `EventBuilder::tag_event`; the builder chooses the
  rows and skips those the draft already has. Any other account or event operand is an error that
  changes nothing. `/event reply <event>` calls `EventBuilder::reply` with a finished event and
  returns a new draft object holding the reply's kind and tags; a draft as the parent fails with
  `a draft is not an event; /event sign finalizes it`.
- `ScopeCommand::Apply { relays }` — `/scope apply --relay URL...` adds relays that later
  operations ask by default (`fava.apply`), without making them exclusive; returns `{ relays }`.
- `ScopeCommand::New { relays, exclusive_relays, account }` — `/scope new [--relay URL]...
  [--exclusive-relay URL]... [--account KEY]` makes a scope object. A flag is named for the
  `fava::Scope` field it sets and means that one thing wherever it appears: `--relay` is
  `Sources::on_relays` (additive to the routers' picks, as in `/scope apply`), `--exclusive-relay`
  is `Sources::exclusive_relays` (the complete relay set, no routers; a read admits events seen on
  these relays and the `--relay` ones), `--account` is `Scope::account`. A flag left out inherits
  the default scope when the scope is used. The object reads as `{ account, relays,
  exclusive_relays }`, `null` for an inherited field, and is not edited.
- `SubscribeCommand` — `/subscribe [--scope $scope] <filters>` opens a real `Scoped::subscribe`
  `Subscription` and returns it as an object. `<filters>` is one NIP-01 filter object or an array
  of them (`ids`, `authors`, `kinds`, `since`, `until`, `limit`, `#<letter>`); any other key is an
  error. Without `--scope` it subscribes through `fava.default()`. The object reads as
  `{ closed, eose, event_count, events }`, current each time it is read: `events` are the events
  the subscription holds now, newest first, in the shape of `event_output`; `event_count` is their
  number; `eose` is true when the subscription has at least one relay request and every one of
  its relay requests has received EOSE and none was closed by its relay. A subscription with no
  relay request (a scope with no relay work, or routers that chose no relay) reads `eose` false
  and stays false: nothing replied, so nothing finished. `limit` bounds the relay's backfill
  only; events that arrive later are held beyond it.
- `WaitCommand` — `/wait $sub [--event-count N]` returns the subscription once `eose` holds and,
  with `--event-count`, it holds exactly N events. It wakes on the subscription's own change
  signals, with no polling, and ends at the engine's 30 s deadline. A relay closing a request
  fails it. `/expect $sub.eose == true` after `/wait` is the check that a read finished, so a
  following `/expect $sub.event_count == 0` proves absence.
- `CloseCommand` — `/close $sub` drops the subscription and its relay requests and returns it,
  which then reads `{ closed: true, eose: false, event_count: 0, events: [] }` and takes no later
  event. A second `/close`, or a `/wait`, on a closed subscription fails.

- `RelayCommand` — `/relay document <url>` waits for the relay's NIP-11 document
  (`{ relay, name }`); `/relay sent <url> [--id] [--kind] [--author] [--within-seconds] [--limit]`
  returns what that relay itself sends for a filter (`{ relay, events }`); `/relay list` returns
  every relay the pool holds (`[{ relay, account, connected }]`); `/relay show <url> [--account
  <pubkey>]` returns one of them with the REQs on its wire (`{ relay, account, connected,
  subscriptions: [{ id, filters, holders, state, message, eose }] }`, `state` being `pending`,
  `active` or `closed`). `list` and `show` read `FavaRelayPools::relays()` and
  `Relay::subscriptions()`: they create no relay, open no connection and read no NIP-11, and `show`
  fails when the pool holds no relay for that URL and account. `listed_events` is the
  `{ id, created_at, occurrences }` rendering `/relay sent` uses.

- `RouterCommand` — the routers an app installed with `install_routers(&fava, state)` from
  `Commands::configure`, which installs `Outbox` then `Fallback`, both without relays, and keeps
  their handles in the session state. `/router list` returns `[{ router, relays }]`, `outbox`
  (its relays are the indexers) then `fallback`; `/router outbox add <relay>` and `/router
  fallback add <relay>` call `Outbox::add` and `Fallback::add` and return `{ router, relays }`
  after the add. Open routes gain an added relay. A script gives a routed read its relays first:

  ```text
  /router outbox add $env.FAVA_E2E_INDEXER_URL
  /router fallback add $env.FAVA_E2E_FALLBACK_URL
  ```

  Without a call to `install_routers` the command fails.

## Objects

A shared module that owns objects keeps them in a state type in the `Session` and implements
`Objects` for it. `Session::new_object::<T>()` returns an `ObjectId` and records that `T` owns
it; the engine then routes `$` reads, `/inspect` and edits of `ObjectRef::App(id)` to `T::inspect`
and `T::edit`. A mounting app writes no routing. A command takes an object argument with
`#[arg(value_parser = parse_object)] event: ObjectId`.

```rust
use std::collections::BTreeMap;

use e2e_repl::{
    CommandError, Edit, ObjectId, ObjectRef, Objects, Operand, Output, Session, Binding,
};

#[derive(Default)]
struct Counters(BTreeMap<ObjectId, u64>);

impl Objects for Counters {
    fn inspect(&self, object: ObjectId) -> Result<Output, CommandError> {
        Ok(Output::record([("count", self.0[&object].into())]))
    }

    fn edit(&mut self, object: ObjectId, field: &str, edit: Edit) -> Result<(), CommandError> {
        match (field, edit) {
            ("count", Edit::Assign(Operand::Value(value))) => {
                let count = value.as_u64().ok_or_else(|| CommandError::new("not a number"))?;
                self.0.insert(object, count);
                Ok(())
            }
            _ => Err(CommandError::new("only `count` can be assigned a number")),
        }
    }
}

fn new_counter(session: &mut Session) -> Binding {
    let object = session.new_object::<Counters>();
    session.state::<Counters>().0.insert(object, 0);
    ObjectRef::App(object).into()
}
```

An edit that returns an error changes nothing, and `$e = $counter.count = "x"` captures it. A successful `$counter.count = 2` yields `2`.
`Edit::Append` and `Operand::Object` reach the module the same way.

## Read helpers

These are what an app's own commands call to open and wait on a read; none of them are commands
themselves.

None of these have a deadline of their own — the command engine's existing 30-second command
deadline (see Behaviour) is what actually bounds a call to one of them from inside a command,
failing it with `/<path>: did not finish within the 30 s command deadline`; called from anywhere
else, they wait exactly as long as the condition takes to become true. Each one's own failure
message, below, is a different, narrower condition than that engine timeout, and is what an
`/expect` script actually matches on.

- `subscribe_on` opens one scoped subscription restricted to exactly one relay (`exclusive_relays`
  set to that relay alone, `on_relays` cleared), returning the subscription and the REPL's event
  collection. `collect_events(scope, filters)` supplies the same collection for another scope.
  These helpers apply incremental items to an ID map and order events when a command reads them.
- `live_author_filters` builds a `fava::FilterInput` whose filter's `authors` tracks a
  `Live<BTreeSet<PublicKey>>`: replacing the author set refilters the existing subscription instead
  of opening a new one.
- `wait_for_eose` waits until every one of a subscription's current relay demands has reached
  EOSE, failing with `<relay> closed the query: <message>` if any closes first, or with
  `the demand observation closed` if the demand observation itself closes. Zero current demands is
  not vacuously complete — it keeps waiting until at least one demand exists and every one of them
  has reached EOSE. EOSE only says a relay caught up; it does not say a later accepted record has
  reached the observation (see `wait_for_events`).
- `wait_for_events` waits for that same EOSE condition on every current relay demand — the same
  `<relay> closed the query: <message>` and `the demand observation closed` failures apply, and
  zero demands is likewise never vacuously satisfied — *and* a caller predicate over the current
  independently sampled events and demands holds, re-checking them on every event or
  demand change (failing with `the event collection closed` if the event collection itself
  closes); a route added after it starts is picked up and awaited too. It returns the exact `Capture`
  that made the predicate true; read that returned value instead of taking a fresh snapshot
  afterward, since the live value can have already moved on by the time you look again.
- `wait_until` is the lower-level primitive both build on: given a `&mut Live<T>` and a predicate,
  it rereads the live value and awaits a change until the predicate holds, failing with
  `the observation closed` if the live value itself closes first (or returning a caller-supplied
  `Err` to stop early on a value that can never become right — two winners, a closed REQ), and
  otherwise returning the `Capture` that satisfied it. It consumes wakes from the view's own cursor,
  so reuse the same `&mut Live<T>` across calls that should pick up where the last one left off —
  a fresh `.changes()` cursor starts from the current snapshot and
  shares no history with it.

```rust
use std::collections::BTreeSet;
use std::sync::Arc;

use e2e_repl::{live_author_filters, subscribe_on, wait_for_eose, wait_for_events};
use e2e_support::MemoryPublicationStore;
use fava::Fava;
use fava_live::Value;
use fava_relay::Transport;
use fava_primitives::{Kind, PublicKey, RelayUrl};

async fn read_for_author(
    transport: Arc<dyn Transport>,
    relay: RelayUrl,
    author: PublicKey,
) -> Result<usize, Box<dyn std::error::Error>> {
    let cache = Arc::new(fava_event_store::EventStore::new(
        fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()),
    ));
    let fava = Fava::new(MemoryPublicationStore::new(), cache, transport)?;
    let authors = Value::new(BTreeSet::from([author]));
    let (subscription, mut records) = subscribe_on(&fava, relay, live_author_filters(Kind::TEXT_NOTE, authors.live()));

    wait_for_eose(&subscription).await?; // every current demand reached EOSE
    let level = wait_for_events(&subscription, &mut records, |records, _| !records.is_empty()).await?;
    Ok(level.value().len()) // the records that actually made the predicate true, not a reread
}
# fn main() {}
```

## Rendering a result

`Output` is the `enum` every command returns: `Null`, `Bool`, `Number(u64)`, `Text(String)`,
`List(Vec<Output>)`, `Record(Vec<(String, Output)>)` (fields keep the order given, not sorted).
It derives `Debug`, `Clone`, `PartialEq` and `Eq`, so a test can build an expected `Output` and
compare it directly instead of rendering both sides to text. `Output::record([(name, value), ...])`
builds a `Record` from fixed fields; `From` is implemented for `bool`, `u64`, `u16`, `&str`,
`String`, `fava-primitives`'s `PublicKey` and `EventId` (both render as lowercase hex), `&RelayUrl`,
and `Option<T>`/`Vec<T>` over anything that is itself `Into<Output>`.
`CommandError` is the one error type every command returns: `CommandError::new(message)` for a
message the command wrote itself, `CommandError::from_error(&e)` to name a fava2 error by its
`Debug` form (what `/expect`-driven scripts actually match on). It implements `Display` (its
message) and `std::error::Error`, so `?` works against it from a function returning
`Result<_, Box<dyn std::error::Error>>`, as the examples in this README do. `event_output` renders
an `Event` as `{ id, author, kind, created_at, content, tags }`, and `tags_output` renders a
`Tags` as a list of rows, each a list of strings (the tag's name, then its values) — both exist so
an app's own event-reading commands render events the same way the shared commands do.

```rust
use e2e_repl::Output;
use fava_event_builder::EventBuilder;
use fava_signer_local::LocalSigner;
use fava_accounts::Signer;
use fava_primitives::Kind;

let event = EventBuilder::new().kind(Kind::TEXT_NOTE).content("hello")
    .finalize(LocalSigner::generate().public_key()).unwrap();
let rendered = Output::record([
    ("id", event.id.into()),
    ("content", event.content.as_str().into()),
]);
assert_eq!(rendered.render(), format!(r#"{{"id":"{}","content":"hello"}}"#, event.id.to_hex()));
```

## `run`, `Session` and `States`

`run::<App>()` is the whole entry point: it builds and owns a Tokio multi-thread runtime itself
(fava2 starts its own tasks when `Fava` is built, so `Fava` is built on that runtime), assembles
the session, then reads lines from a terminal or a script until input ends or, in a script, a line
fails. Call it from a plain, non-`async` `fn main()`, as in every example here — calling it from
inside a task already running on a Tokio runtime panics, since a runtime can't be started from
within one. It returns `ExitCode::SUCCESS` or `ExitCode::FAILURE` for `main` to return directly.

`Session` is one REPL session: `Session::fava() -> &Fava` is the app's assembled `Fava`, used to
sign, publish, scope and read; `Session::state::<T>() -> &mut T` is the app's own per-type state
(see Behaviour). `States` backs it: `States::get::<T>() -> &mut T` does the same per-type
`Default`-on-first-use lookup `Session::state` delegates to. An app can construct its own
`States::default()` and call `get` on it directly, but there's no reason to — the engine already
keeps one per session, reachable only through `Session::state::<T>()`.

## API

```text
fn run<C: Commands>() -> ExitCode

trait Commands: Subcommand + Send + 'static {
    fn run(self, session: &mut Session) -> impl Future<Output = Result<Binding, CommandError>> + Send;
    fn configure(fava: Fava, state: &mut States) -> Result<Fava, Box<dyn Error>> { .. }   // default: unchanged
    fn event_cache() -> Result<Arc<dyn EventCache>, Box<dyn Error>> { .. } // default: memory LRU
}

impl Session {
    fn fava(&self) -> &Fava
    fn event_cache(&self) -> &Arc<dyn EventCache>
    fn state<T: Default + Send + Sync + 'static>(&mut self) -> &mut T
    fn new_object<T: Objects>(&mut self) -> ObjectId
}

enum Binding { Output(Output), Reference(ObjectRef) }   // From<Output>, From<ObjectRef>
enum ObjectRef { Account(PublicKey), App(ObjectId) }
struct ObjectId(..);                                    // Copy, Ord; made by Session::new_object
enum Edit { Assign(Operand), Append(Operand) }
enum Operand { Value(serde_json::Value), Object(ObjectRef) }
trait Objects: Default + Send + Sync + 'static {
    fn inspect(&self, object: ObjectId) -> Result<Output, CommandError>;
    fn edit(&mut self, object: ObjectId, field: &str, edit: Edit) -> Result<(), CommandError>;
}
fn parse_object(text: &str) -> Result<ObjectId, CommandError>   // clap value_parser of an object argument

struct States(..);
impl States {
    fn get<T: Default + Send + Sync + 'static>(&mut self) -> &mut T
}

enum KeyCommand { Generate }
impl KeyCommand { async fn run(self, session: &mut Session) -> Result<Output, CommandError> }

enum AccountCommand { New, AddSigner { private_key: String }, Select { public_key: PublicKey } }
impl AccountCommand { async fn run(self, session: &mut Session) -> Result<Binding, CommandError> }

enum EventCommand {
    New,
    From { json: String },
    Sign { event: ObjectId, account: Option<PublicKey> },
    Validate { event: ObjectId },
}
impl EventCommand { async fn run(self, session: &mut Session) -> Result<Binding, CommandError> }
// The finished event an event object holds; a draft fails.
fn stored_event(session: &mut Session, object: ObjectId) -> Result<Event, CommandError>

enum ScopeCommand {
    Apply { relays: Vec<RelayUrl> },
    New { relays: Vec<RelayUrl>, exclusive_relays: Vec<RelayUrl>, account: Option<PublicKey> },
}
impl ScopeCommand { async fn run(self, session: &mut Session) -> Result<Binding, CommandError> }

struct SubscribeCommand { filters: String, scope: Option<ObjectId> }
struct WaitCommand { subscription: ObjectId, event_count: Option<usize> }
struct CloseCommand { subscription: ObjectId }
// each: async fn run(self, session: &mut Session) -> Result<Binding, CommandError>

enum RelayCommand {
    Document { relay: RelayUrl },
    Sent { relay: RelayUrl, id: Option<EventId>, kind: Option<u16>, author: Option<PublicKey>, within_seconds: Option<u64>, limit: Option<usize> },
    List,
    Show { relay: RelayUrl, account: Option<PublicKey> },
}
impl RelayCommand { async fn run(self, session: &mut Session) -> Result<Binding, CommandError> }

enum RouterCommand { List, Outbox(OutboxCommand), Fallback(FallbackCommand) }   // OutboxCommand/FallbackCommand::Add { relay }
impl RouterCommand { async fn run(self, session: &mut Session) -> Result<Binding, CommandError> }
fn install_routers(fava: &Fava, state: &mut States)   // for Commands::configure

fn listed_events<'a>(events: impl IntoIterator<Item = &'a Arc<Event>>, cache: &dyn EventCache) -> Output

fn subscribe_on(fava: &Fava, relay: RelayUrl, filter_input: impl Into<FilterInput>) -> (Subscription, Live<Arc<[Arc<Event>]>>)
fn collect_events(scope: &Scoped, filters: impl Into<FilterInput>) -> (Subscription, Live<Arc<[Arc<Event>]>>)
fn live_author_filters(kind: Kind, authors: Live<BTreeSet<PublicKey>>) -> FilterInput
async fn wait_for_eose(subscription: &Subscription) -> Result<(), CommandError>
async fn wait_for_events(
    subscription: &Subscription,
    records: &mut Live<Arc<[Arc<Event>]>>,
    done: impl FnMut(&[Arc<Event>], &[fava::RelayRequest]) -> bool,
) -> Result<Capture<Arc<[Arc<Event>]>>, CommandError>
async fn wait_until<T: Send + Sync + 'static>(
    live: &mut Live<T>,
    done: impl FnMut(&T) -> Result<bool, CommandError>,
) -> Result<Capture<T>, CommandError>

enum Output { Null, Bool(bool), Number(u64), Text(String), List(Vec<Output>), Record(Vec<(String, Output)>) }
impl Output {
    fn record<const N: usize>(fields: [(&str, Output); N]) -> Self
    fn render(&self) -> String
    fn to_json(&self) -> serde_json::Value
    fn from_json(value: serde_json::Value) -> Result<Output, CommandError>   // whole non-negative numbers only
    // From<bool|u64|u16|&str|String|PublicKey|EventId|&RelayUrl> and From<Option<T>|Vec<T>> where T: Into<Output>
}
fn event_output(event: &fava_primitives::Event) -> Output
fn tags_output(tags: &fava_primitives::Tags) -> Output

struct CommandError(..);
impl CommandError {
    fn new(message: impl Into<String>) -> Self
    fn from_error(error: &impl Debug) -> Self
    fn message(&self) -> &str
}
```

`Subscription`, `Fava`, `FilterInput`, `fava::RelayRequest` are `fava`'s own types; `Live<T>`, `Capture<T>` are
`fava_live`'s; `Event` is `fava_primitives`'s; `EventCache` is `fava_event_store`'s —
each crate's own README documents its own contract. This crate only adds the REPL-facing
plumbing around them.
