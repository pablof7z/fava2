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

- **Lines.** `/command words`, `$name = /command words`, `#` comments, blank lines. A word in
  double quotes keeps its spaces (`\"` and `\\` escape, and nothing else does) and is never
  resolved: a quoted `"$x"` is the literal text `$x`. `$` is special only at the very start of a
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
  value; `/help` (clap's own) prints
  the command tree at the current position.
- **Expected failures.** `$e = /command` binds `{ error: true, message }` and the script goes on
  when the app command's own `run` fails; check it with `/expect $e.error == true` and
  `/expect $e.message == "<exact message>"`. Failures before `run` (unknown command, bad or
  missing arguments, an unbound `$ref`, the deadline) end the script, as does `$e = /expect ...`.
  A success has no `error` field.
- **Counts.** `.count` after a list is its length: `/expect $x.pending.count == 0`.
- **Deadline.** Every command — built-in or the app's own — is cancelled and fails naming the
  deadline if it has not finished within 30 seconds.
- **Session state.** `Session::state::<T>()` is one app-chosen `T: Default` value kept across
  lines (a live composition, an accumulator), made with `Default` the first time it's asked for.

`/key generate` returns `{ private_key, public_key, nsec, npub }`. `/account add-signer` accepts
a private key as hex or nsec and returns `{ npub, pubkey }`, where `pubkey` is hex.
NIP-19 encoding and decoding use `fava-nip19`; `fava-signer-local` checks private-key validity.

## Building an app

An app defines one `#[derive(Subcommand)]` enum whose variants are the shared commands it mounts
(any of `KeyCommand`, `AccountCommand`, `ScopeCommand`) plus its own, implements `Commands::run` by
delegating each shared variant to that command's own `run(session)` and handling its own variants
directly, then calls `run::<App>()` from `main`. `Commands::run` returns whatever that line should
print and (if the line was `$x = ...`) bind.

```rust
use clap::Subcommand;
use e2e_repl::{AccountCommand, CommandError, Commands, KeyCommand, Output, Session};

#[derive(Subcommand)]
enum App {
    #[command(subcommand)]
    Key(KeyCommand),
    #[command(subcommand)]
    Account(AccountCommand),
    /// Returns its argument unchanged.
    Echo { text: String },
}

impl Commands for App {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Echo { text } => Ok(text.into()),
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
holding up to 1,000 event and metadata entries); `Commands::configure(fava: Fava) -> Result<Fava, _>` runs *after*, on the already-fully-
built `Fava` — installing routers with `fava.routing().install(..)` is the common case — and so
can't replace the publication store, the transport, or the cache `event_cache` already chose; it
defaults to returning the `Fava` unchanged. See
`examples/e2e/relay-query-routing-explorer/src/main.rs` for a real app using both, routing through
`fava-router-outbox` and `fava-router-fallback` and opening a SQLite-backed cache.

## Shared commands

- `KeyCommand::Generate` — a disposable key pair: `{ private_key, public_key, nsec, npub }`,
  with hexadecimal keys and their explicitly named Bech32 encodings.
- `AccountCommand` — backed by the session's `Fava::accounts()`: `AddSigner { private_key }`
  attaches a local private key as a signer and returns `{ npub, pubkey }`; `Select { public_key }`
  selects a known account for scoped signing and returns `{ public_key }`.
- `ScopeCommand::Apply { relays }` — `/scope apply --relay URL...` adds relays that later
  operations ask by default (`fava.apply`), without making them exclusive; returns `{ relays }`.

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
    fn run(self, session: &mut Session) -> impl Future<Output = Result<Output, CommandError>> + Send;
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> { .. }               // default: unchanged
    fn event_cache() -> Result<Arc<dyn EventCache>, Box<dyn Error>> { .. } // default: memory LRU
}

impl Session {
    fn fava(&self) -> &Fava
    fn event_cache(&self) -> &Arc<dyn EventCache>
    fn state<T: Default + Send + Sync + 'static>(&mut self) -> &mut T
}

struct States(..);
impl States {
    fn get<T: Default + Send + Sync + 'static>(&mut self) -> &mut T
}

enum KeyCommand { Generate }
impl KeyCommand { async fn run(self, session: &mut Session) -> Result<Output, CommandError> }

enum AccountCommand { AddSigner { private_key: String }, Select { public_key: PublicKey } }
impl AccountCommand { async fn run(self, session: &mut Session) -> Result<Output, CommandError> }

enum ScopeCommand { Apply { relays: Vec<RelayUrl> } }
impl ScopeCommand { async fn run(self, session: &mut Session) -> Result<Output, CommandError> }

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
