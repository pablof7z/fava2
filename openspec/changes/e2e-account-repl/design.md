> Reconciled with master on 2026-09-24: `View`, `scoped-operations`, `plain-event-store`
> and the widened `one-door-per-account-transition` are gone from the plan. The REPL
> uses `Fava`, `FavaHandle` and `Accounts` as they are.

## Context

See proposal.md for the user's direction. Both parts are built on master; the fava2 surface below is what they call.

State the design depends on:

- **`examples/crates/e2e-support`** owns relay fixtures only: `live/run-supervised.py`, the fixture scripts, and the `nip01-wire` helper. The helper's modes are `verify|sign-auth|pubkey|nsec` (`src/bin/nip01_wire.rs`). The crate has no library (`src/` holds only `bin/`).
- **Fixture launch.** The supervisor starts relays, runs one app command after `--`, then tears the relays down. It injects `FAVA_E2E_RELAY_URL` for the `ordinary` profile, and never sets the app's stdin (`grep -n stdin examples/crates/e2e-support/live/run-supervised.py` prints nothing; `grep -n FAVA_E2E_RELAY_URL` on the same file finds it), so a test can pipe a script through it.
- **`Fava` and `FavaHandle`.** `Fava<P>` is `Clone`, has no `Drop`, and ends with an explicit `shutdown()` (`crates/fava/src/lib.rs`). `Fava::scoped(&self, Scope) -> Result<FavaHandle<P>, ScopeError>` snapshots the shared defaults and applies one local scope. `FavaHandle::{sign, publish, subscribe, watch, query, count}` read that scope.
  - **`Scope`** is `fava_scope::Scope { account: Update<Option<PublicKey>>, sources: Sources { relays, on_relays, exclusive_relays, cache, routing } }`, re-exported by `fava`. It has no builder methods; the REPL builds it as a struct value.
  - **Routing default.** `relays` and `routing` default to true. Naming `on_relays` or `exclusive_relays` turns routing off for that scope.
- **The accounts door.** `Fava::accounts()` returns the `Accounts`. `Fava` also keeps account passthroughs (`log_in`, `switch_account`, `log_out`, `add_signer`, `remove_account`, …). The REPL calls `Accounts` only; it does not need the passthroughs deleted (decision 10.3).
- **Live accounts.** `Accounts::live()` attaches an independent cursor. `Live::level()` reads value, revision and closure as one `Level` (`crates/fava-live/src/lib.rs`, `Level::{value, revision, is_closed}`). `Live::changed()` returns `Closed` once the producer closes, and closure is readable before a waiter sees `Closed`. A new value starts at revision 0, and `Accounts::new` commits nothing.
- **Transitions that change nothing commit nothing.** `select_account` of the current account and `clear_current_account` with none current return before `commit`, so the revision does not move. `remove_account` clears the current account when it names it.
- **The signer fact.** `Account::can_sign() -> bool` and `Account::signer_availability()` are today's fields. `Accounts::sign(builder, Option<PublicKey>)` fails `SignError::SignerUnavailable` for an account with no available signer, and `SignError::NoCurrentAccount` with no current account.
- **Shutdown closes the accounts value.** `Fava::shutdown` shuts `Accounts` down, and the final snapshot stays readable. Today no `Accounts` transition or `Accounts::sign` checks for shutdown, and a transition that commits afterwards panics while holding the state lock (decision 10.5).
- **Relay answers.** A subscription's `Results.relays[url].eose` says a relay has sent EOSE for every REQ the subscription holds there, and `closed` holds its CLOSED message (`crates/fava-subscriptions/src/lib.rs`, `RelayReply`).
- **Terminal publications.** `PublicationState::is_terminal` stays, and `all_destinations_accepted`, `destinations` and `answers` are its readers. A publication is terminal only for explicit destinations.
- **Stores.** No in-memory event store exists. Every example assembles `Events::new(SqliteEventStore::create(<temp file>, Default::default())?)` with `MemoryPublicationStore` (`examples/e2e/reactive-feed/main.rs`, `assembly`).

## Goals / Non-Goals

**Goals:**
- the engine the account app needs now, shaped so the next vertical adds only its domain commands;
- one account app: `live-identities` is absorbed and deleted, and every claim it makes is proven by a script;
- every scenario in both specs checked by a checked-in script or a unit test, with no pty.

**Non-Goals:**
- routed publishing, routers, NIP-42 authentication: the REPL's `Fava` installs no routers and declines AUTH;
- contacts and NIP-05 in this first cut. Both are owed to the account app as follow-up changes: contacts once fava2 can build a list for an account that has none, and NIP-05 once fava2 owns HTTP (decision 10);
- migrating or deleting the other eight existing apps (decision 11);
- a plugin system, a command registry, dynamic loading, a scenario format, or history files.

## Decisions

### 1. Two example crates; nothing in fava2

- **`examples/crates/e2e-repl`** (package and lib `e2e-repl` / `e2e_repl`, `publish = false`) is the engine plus the plumbing every vertical shares.
  - **Modules:**
    - `line`: words, binding, references;
    - `output`: `Output`, `Secret`, rendering;
    - `run`: modes, prompting, the deadline, `Session` and its account watches, and the built-in `/expect`, `/expect-failure`, `/help` and `/shutdown`;
    - `account`: `KeyCommand`, `AccountCommand`;
    - `args`: `PublishArgs`, `ReadArgs`, added in part 2 (decision 13);
    - the one `Fava` it assembles and owns, and, from part 2, the `Session::fava` its commands reach it through.
  - **Why it sits beside `e2e-support`:** it is the second example-only shared crate. `e2e-support` stays the fixture owner, because launching relays and driving an app are different jobs.
  - **One crate, not one per concern** (the user's 2026-08-28 question). Every piece is used only by an app, and always together; separate `login`, `render` and `replay` crates would each have the same single consumer.
  - **"Replay"** is running recorded command lines, which scripted mode does. The account app needs no event replay, so none is built.
- **`examples/e2e/account`** (package `fava2-account`, binary `account`) holds only the account vertical's own commands: `/profile`, `/relay-list`.
- **Nothing lives in fava2.** No crate under `crates/` depends on either crate, and no fava2 API is added for the REPL. Where the REPL needs something fava2 lacks, it is decision 10's finding, not REPL code.
### 2. reedline + clap still fit

Re-checked on 2026-09-14 against the crates.io index cache and `~/.cargo/registry/cache`; nothing about them changed since:

| Crate | Latest | Cached | Role |
| --- | --- | --- | --- |
| `clap` | 4.6.6 | yes, with `clap_builder` 4.6.6, `clap_derive` 4.6.4, `clap_lex` 1.1.0, `anstream` 1.0.0, `anstyle` 1.0.14, `strsim` 0.11.1, `heck` 0.5.0 | turns one command's words into the command's typed arguments, and supplies `/help` |
| `reedline` | 0.51.0 | no: 0.49.0 is cached. 0.51.0's own crate and its new `itertools ^0.15` are not; its other direct dependencies are (`crossterm` 0.29.0, `nu-ansi-term` 0.50.3, `strum` 0.28.0, `thiserror` 2.0.19+, `unicode-segmentation` 1.13.3, `unicode-width` 0.2.2, `unicase` 2.9.0, `fd-lock` 4.0.4, `strip-ansi-escapes` 0.2.1, `chrono`) | line editing and session history, interactive mode only |
| `crossterm` | 0.29.0 (reedline's own) | yes | reading a secret prompt with echo off |

- **Locked today.** `grep -n -E 'name = "(clap|reedline|crossterm)"' Cargo.lock` prints nothing: the root graph holds none of the three (`grep -n -E 'name = "(rusqlite|imbl)"' Cargo.lock` finds two, so the search can hit), and no manifest or source names `clap` or `reedline`.
- **Pins.** Pin the latest, as `rusqlite` and `imbl` were: `clap = { version = "=4.6.6", features = ["derive"] }`, `reedline = { version = "=0.51.0", default-features = false }`, `crossterm = "=0.29.0"`.
- **One networked fetch.** It adds the missing `.crate` files for Cargo and Bazel. After it, `--offline` and `--repository_disable_download` hold.
- **reedline's `sqlite` feature stays off.** It would pull `rusqlite/bundled` next to `fava-event-store-sqlite`'s, and history lives in memory anyway.
- **Bazel resolution.** All three resolve through the existing `crate.from_cargo(name = "crates", cargo_lockfile = "//:Cargo.lock", manifests = ["//:Cargo.toml"])` (`MODULE.bazel:55-59`), with `clap_derive` via `all_crate_deps(proc_macro = True)`. No new repository is needed.
- **Why they still fit.**
  - `Reedline::read_line` is blocking. It runs on a dedicated thread, as `live-identities` does for stdin (`read_stdin` in `src/main.rs`).
  - clap parses a word list with no binary name.
  - A script never constructs reedline, so scripted runs need no terminal.

### 3. The line grammar and the binding form

```text
# a comment
$bob = /key generate
$me = /account add-signer $bob.secret_key
/expect $me.public_key $bob.public_key
$p = /profile set --name "Bob Smith" --relay $env.FAVA_E2E_RELAY_URL
/expect $p.answers.0.accepted true
```

- **Words.** Split on spaces. `"…"` makes one literal word with `\"` and `\\` escapes. It is a hand-written splitter, not `shlex`, because substitution must know whether a word was quoted.
- **References.** Only a whole unquoted word matching `$name(.field|.N)*` or `$env.NAME` is replaced, so `$` inside other words is ordinary text. A replaced value is one argument.
- **Binding form: `$name = /command`.** The user offered two forms in one message: "wouldn't `=> [variable]` be better... or maybe even `bobPubkey = /command`?" This design takes the second.
  - **The name is at the left edge.** A reader scanning a script for where `$p` came from reads line starts, not line ends. It is the assignment form of every language he writes.
  - **The command is untouched after `= `.** The rest of the line is exactly what a person types without binding.
  - **`$` at binding and use.** That matches how he wrote reads (`$bobsKey`), gives a variable one spelling everywhere, and leaves a bare `name = …` line meaningless rather than ambiguous.
  - **No capture step.** The whole result binds, and fields are read as `$bob.public_key`.

### 4. How a command declares its arguments and its result

```rust
// e2e-repl
pub trait Commands: clap::Subcommand + Send + 'static {
    fn run(self, session: &mut Session) -> impl Future<Output = Result<Output, CommandError>> + Send;
}

/// One REPL session: the app's `Fava` and the account watches kept across lines.
pub struct Session {
    fava: Fava<MemoryPublicationStore>,
    watches: BTreeMap<u64, Live<AccountsSnapshot>>,
    last_watch: u64,
}

impl Session {
    /// The app's `Fava` (part 2).
    pub fn fava(&self) -> &Fava<MemoryPublicationStore>;
    /// Keeps `watch` past this line and returns the number later lines name it by.
    pub(crate) fn add_watch(&mut self, watch: Live<AccountsSnapshot>) -> u64;
    /// The watch under `number`.
    pub(crate) fn watch(&mut self, number: u64) -> Result<&mut Live<AccountsSnapshot>, CommandError>;
    /// Stops keeping the watch under `number`.
    pub(crate) fn remove_watch(&mut self, number: u64);
}

pub fn run<C: Commands>() -> std::process::ExitCode;

// examples/e2e/account/src/main.rs
#[derive(clap::Subcommand)]
enum AccountApp {
    #[command(subcommand)]
    Key(e2e_repl::KeyCommand),         // /key generate
    #[command(subcommand)]
    Account(e2e_repl::AccountCommand), // /account add-signer|add|select|clear-current|remove|list|watch|changed|sign
    #[command(subcommand)]
    Profile(Profile),                  // /profile set|show
    #[command(subcommand, name = "relay-list")]
    RelayList(RelayList),              // /relay-list set|show
}

fn main() -> ExitCode { e2e_repl::run::<AccountApp>() }
```

- **Arguments are clap derive fields.** A non-`Option` field is required; an `Option` or `Vec` field is optional. Value parsers turn words into `PublicKey` (npub or hex), `RelayUrl`, `Kind` and `Secret`. The engine strips the leading `/` and hands the words to clap, so `/help` and `--help` come from the same declarations.
- **The result is an `Output`:** `Null`, `Bool`, `Number`, `Text`, `List`, `Record` (fields in declared order) and `Secret`. `Output::record([("public_key", key.into())])` and `From` impls for `PublicKey` (renders `npub`), `EventId` (hex) and `RelayUrl` build it. A command returns its whole result; the engine renders and binds it.
  - The name avoids `fava_live::Value`, which apps import beside it.
- **Errors.** `CommandError` carries a message made from a fava2 error's `Debug` form, so it names the variant (`UnknownAccount(…)`).
- **Why not `serde::Serialize` results:** serialising a secret would print it. `Output::Secret` makes hiding a property of the value, not of each renderer.
- **Why a trait with static dispatch:** one `Subcommand` enum per app gives clap the whole grammar at once. A dynamic registry would be generality no app needs.
- **Why `&mut Session`, not `&Fava`:** `/account watch` needs somewhere to keep its watch (decision 7). One line runs at a time, so the session is borrowed mutably for that line only.
- **Visibility.** `Session::fava` is public from part 2, when `/profile` calls it from another crate. `add_watch`, `watch` and `remove_watch` are crate-private: `/account watch` and `/account changed` are their only callers (decision 13).

### 5. Missing arguments: prompt or fail

- **Detection.** clap reports missing arguments as rendered usage text (`clap_builder-4.6.6/src/parser/validator.rs:370-400`), not as ids. So on `ErrorKind::MissingRequiredArgument` the engine computes which are missing itself: it resolves the subcommand from the words, takes that subcommand's `get_arguments()` that are required, and removes those the words already give (a positional by count, an option by its `--long`).
- **Scripted.** It fails the line: `line 4: /account select: missing public_key`.
- **Interactive.** It asks `public_key: ` for each through reedline. When the argument's value parser is `Secret`, it reads through `crossterm` with echo off. It appends each answer to the words, as a positional or `--id value`, and parses again.
- **One reader, one request at a time.** The input thread reads only when the engine asks: for the next command line, or for one prompt's answer. A prompt, the no-echo secret read included, is a request on that same channel. So reedline never reads ahead of a prompt, and an answer never lands in the next command line.
- **Nothing defaults.** No command declares an argument group or a `default_value` on a required argument. Optional arguments have their documented meaning: no public key means the current account; no `--kind` means kind 1; no `--relay` on a read means no relay.
- **Testing without a pty.** The loop reads through a private `Input` with `terminal` and `script` implementations. Unit tests drive prompting through a test `Input` that records whether a secret was asked for with echo off.

### 6. Scripts and assertions

- **Mode.** `std::io::stdin().is_terminal()` decides. Scripts are plain text files of command lines, `examples/e2e/account/scripts/*.txt`. Tests pipe them to the binary; a person can run `account < scripts/accounts.txt` or type the same lines.
- **Scripted output.** Each command line is echoed as `> <line as written>`, so secrets passed by reference stay references, then its JSON result. Errors go to stderr with the line number. Exit 0 or 1.
- **Assertions** are two built-in commands of the same grammar:
  - **`/expect <actual> <expected>`** compares two arguments, which are scalars by the substitution rule, by their text. Lists and records are reached by reference (`$l.relays.0.read`), so equality never needs a structural rule.
  - **`/expect-failure <command line>`** runs the rest of the line, which must fail, and returns `{ message }`. A reference that fails inside it counts as the inner line failing.
- **Why there is no expression language:** the user asked for no scenario format and no prose assertions. Scalar equality over bound results covers every scenario in both specs. Revisions are compared as literals because every script starts a fresh process, whose accounts start at revision 0 (Context).
- **Relay values.** `$env.NAME` gives scripts fixture values without templating the script.

### 7. The `Fava`, the session, shutdown, the argument groups, and waiting

- **The `Fava`.** `e2e_repl::run` builds and owns one `Fava<MemoryPublicationStore>` through `Fava::new(accounts, events, publications)`, over a `SqliteEventStore` created in a per-process temp file (as every example assembles it) and the WebSocket transport `Fava::new` installs. It installs no routers and declines AUTH.
  - **Commands reach it through the session.** In part 1, the engine's own commands reach it through `Session`'s private field. In part 2, `Session::fava()` returns `&Fava<…>`, and `/profile` scopes it with `Fava::scoped`.
  - **Input.** Both `Input` implementations read on a dedicated thread, so fava2's own tasks keep running while a line is awaited. This keeps what `live-identities`' stdin thread does. The thread reads one line per engine request, prompt answers included (decision 5).
  - **No REPL file.** The REPL writes no history or script file. The temp event store is the assembly's, removed when the session ends, best effort.
- **Account watches.** `/account watch` gives the `Live<AccountsSnapshot>` from `accounts().live()` to `Session::add_watch`, which stores it in `watches` under `last_watch + 1`. Numbers start at 1, count up, and are never reused, so a removed number never reaches a newer watch. The result carries that number as `watch`. `/account changed` reads it with `Session::watch` and calls `Session::remove_watch` once the level is closed. A number with no watch fails the line naming the number.
  - **Why a number in a field.** A variable binds a whole result, and records are not arguments (`e2e-repl` spec). So a watch is passed as a scalar field, `$w.watch`, and `Output` needs no handle variant.
  - **Only account watches are kept.** Every subscription and publication handle is dropped before its command returns.
  - **Why no general handle store.** Account watches are the only thing either part keeps across lines. A vertical that must keep something else, such as a feed's subscription, adds its own map in its own change; a type-erased store checked by type would be generality no command here uses.
- **`/shutdown`** is a built-in. It awaits `Fava::shutdown` and returns `null`.
  - **After it,** lines still run and account watches stay kept, so closure can be read. `/account changed` returns the final level with `closed: true`, and `/account list` reads the final snapshot.
  - **Transitions after it are not specified.** Today a transition that commits after shutdown panics (decision 10.5). No script asks for one, and no requirement here covers it.
  - **End of input** drops every account watch, then awaits `Fava::shutdown` unless `/shutdown` already did. A person ends a session with end of input (Ctrl-D).
  - **Why in the engine.** Every vertical has to prove that its owners close. One built-in serves them all, and no app writes its own quit.
- **`PublishArgs`** (clap `Args`): `--relay <url>` (one or more, required) and `--as <public_key>`. It publishes a builder through `fava.scoped(Scope { account, sources: Sources { on_relays: Some(relays), ..Default::default() } })?.publish(builder)`.
  - **Waiting.** It awaits `Publication::changed()` until `current().is_terminal()`, then renders `event_id`, `accepted` (`all_destinations_accepted()`), `destinations`, and actual `answers` as `{ relay, accepted, message }`. Unanswered destinations are derived by set difference.
  - **Why `--relay` is required:** with no routers, a routed publication never becomes terminal.
- **`ReadArgs`** (clap `Args`): `--relay <url>`... and `--no-cache`.
  - **With relays.** It subscribes through a scope naming those relays as `exclusive_relays` (and `cache: Some(false)` under `--no-cache`). It awaits `Live<Results>::changed()` until every named relay has `eose` or `closed`, then reads the newest matching event.
  - **Without relays.** It subscribes through a scope with `relays: Some(false)` (and `cache: Some(false)` under `--no-cache`), so no relay work and no routing. It reads the snapshot at once.
  - **`--no-cache` with no relays** reads nothing and returns `null`. That is the scope's meaning, not an error.
  - **After returning,** the subscription is dropped, so no relay work outlives the command.
- **The command deadline.** 30 s wraps every command in `tokio::time::timeout`. It is the REPL's own promise that neither a person nor a script ever waits unbounded on one line, whatever the command does. `/account changed` waits under it like any command, so a script calls it only after a transition it made.
- **The two waits** call `changed()`, the primitive fava2 has today. They are hand-written loops like every other e2e app's (decision 10.4). `/account changed` is one `changed()` call, not a loop, so it is not a third.

### 8. `/profile` and `/relay-list`

- **`/profile set`** builds a `nostr::Metadata` from the given fields and publishes `EventBuilder::new(Kind::Metadata, metadata.as_json())` through `PublishArgs`.
  - **Replace, not merge.** Merging with a relay's profile would need that profile read first, a second command's job. `set` publishes exactly what it is given.
- **`/profile show`** subscribes to `Filter::new().kind(Kind::Metadata).author(key)` through `ReadArgs`. It decodes the newest `EventRecord`'s Event content with `Metadata::from_json`.
- **`/relay-list set`** builds NIP-65 `r` tags with nostr's `nips::nip65` types. No marker when a URL is both read and write. No URLs publishes an empty list, which is a real NIP-65 meaning.
- **`/relay-list show`** reads kind 10002 the same way, decodes the Event's tags with `Nip65Tag`, and sorts by URL. Accepted and publishing-queue records have the same `EventRecord` shape.

**Why the relay proof is a cache-off read.** The user asked to "inspect relay events/state independently". Here that is `/profile show --relay R --no-cache`: a new subscription that neither reads nor writes the cache.
- **What it can show.** Only events the relay returns to its REQ. Events this process accepted earlier reach only watches open at the time, and are not replayed into a new cache-off watch.
- **Why not a wire-level check.** `nip01-wire` has no REQ mode, and the supervisor tears the relay down when the app exits, so a check from outside the app would need a new supervisor hook. That hook is not built here.
- **If the claim fails,** the scenario "The relay holds the profile" fails, and it becomes a fava2 finding (Risks).

**Why "signed, not published" is a profile read.** `/account sign --kind 0` signs a profile without publishing it. `/profile show` with no relay then shows no publication or accepted event in this process, and `/profile show --relay R --no-cache` shows the relay never received it. That replaces `live-identities`' `published=false`, a string the app printed itself (`src/main.rs:200`).

### 9. The first command set, by fava2 surface

Every `/account` command reaches `Accounts` through `Fava::accounts()` and uses no `Fava` account passthrough (Context).

| Command | Crate | fava2 surface on master |
| --- | --- | --- |
| `/key generate` | e2e-repl | none: `nostr::Keys`, NIP-19 |
| `/account add-signer` | e2e-repl | `Fava::accounts`, `Accounts::add_signer`, `fava_signer_local::LocalSigner::new` |
| `/account add` | e2e-repl | `Fava::accounts`, `Accounts::add_account` |
| `/account select` | e2e-repl | `Fava::accounts`, `Accounts::select_account` |
| `/account clear-current` | e2e-repl | `Fava::accounts`, `Accounts::clear_current_account` |
| `/account remove` | e2e-repl | `Fava::accounts`, `Accounts::remove_account` |
| `/account list` | e2e-repl | `Fava::accounts`, `Accounts::live`, `Live::level`, `Level::{revision, value}`, `AccountsSnapshot::{current, accounts}`, `Account::{public_key, can_sign}` |
| `/account watch` | e2e-repl | the `/account list` surface, `Session::add_watch` |
| `/account changed` | e2e-repl | `Live::{changed, level}`, `Level::{revision, value, is_closed}`, `Session::{watch, remove_watch}` |
| `/account sign` | e2e-repl | `Fava::scoped`, `Scope { account }`, `FavaHandle::sign` |
| `/shutdown` | e2e-repl (built-in) | `Fava::shutdown` |
| `/profile set`, `/relay-list set` | account | `Fava::scoped`, `Scope`/`Sources::on_relays`, `FavaHandle::publish`, `Publication::{changed, current}`, `PublicationState::{is_terminal, all_destinations_accepted, destinations, answers, event}`, `Sent` |
| `/profile show`, `/relay-list show` | account | `Fava::scoped`, `Sources::{relays, exclusive_relays, cache}`, `FavaHandle::subscribe`, `Subscription::live`, `Live::{snapshot, changed}`, `Results::{events, relays}`, `RelayReply::{eose, closed}`, `EventRecord::event` |

- **Names.** Each `/account` command is its `Accounts` method's name without `_account`, in kebab case: `add-signer` (`add_signer`), `add` (`add_account`), `select` (`select_account`), `clear-current` (`clear_current_account`), `remove` (`remove_account`). One vocabulary from fava2 to the command line, so `switch` and `log-out` are not used.
- **No `log-in`.** `Accounts` has no `log_in`; `Fava::log_in` is `add_signer` then `select_account`, a passthrough of two commits. A REPL `log-in` would either call that passthrough (a second door to the same transitions) or invent a two-commit command of its own. `/account add-signer` then `/account select` does the same job through the one door, and the scripts show it. If fava2 later adds `Accounts::log_in`, `/account log-in` is a one-line follow-up.
- **`watch` and `changed`** are the plain words for "keep watching" and "wait for the next change", matching `Live::changed`.
- **`/account list` reads one `Level`,** so `revision`, `current` and `accounts` come from the same commit. The revision is the live value's.
- **`/account sign`** always goes through `Fava::scoped(Scope { account, .. })?.sign(builder)`, with `account` unset without `--as`. It calls `Accounts::sign` underneath and signs no differently than the other callers.
- `/key` and `/account` live in `e2e-repl` because every vertical needs an account and signing. The account app is where they are proven end to end.

### 10. DX findings: commands left out, and what they need

Each finding carries the search that proves it.

1. **Contacts: owed to the account app, once a list can be built for an account that has none.**
   - **Evidence.** `fava_follows::follow(base: &EventRecord, keys)` and `unfollow` still edit an existing list (`grep -n -E "pub fn (follow|unfollow)\(" crates/fava-follows/src/lib.rs` finds both). `git grep -n -E "(^|[^_a-z])(follow|unfollow)\(&" -- examples crates ':!crates/fava-follows'` finds only `examples/e2e/replaceable-update/src/main.rs`, which first builds and publishes a kind 3 by hand. A fresh REPL key has no list, so `/follows add` would have to build one in app code.
   - **Not built.** No change creates the missing surface: `git grep -n -E "fava_lists|fava-lists" -- crates examples` prints nothing, and `ls openspec/changes` lists only this change.
   - **Owed to the account app.** Contacts are in the user's scope for this vertical. `/follows add|remove|show` return as a follow-up change once fava2 can build a list for an account that has none.
2. **NIP-05: owed to the account app, once fava2 owns HTTP.**
   - **Evidence.** `git grep -n -i -E "nip05|nip-05|nip_05" -- crates examples` prints nothing (`git grep -n -i "nip01" -- examples/crates/e2e-support` finds the helper, so the syntax can hit). nostr verifies a fetched `nostr.json` (`nips::nip05::verify_from_json`), but fetching it is an HTTPS GET to the identifier's domain. fava2's only I/O seam, `Transport`, fetches only a relay's NIP-11 document (`fn document(&self, relay: RelayUrl)` in `crates/fava-relay/src/transport.rs`).
   - **Not built.** `git grep -n "http_get" -- crates examples` prints nothing.
   - **Owed to the account app.** NIP-05 is in the user's scope for this vertical. It returns as a follow-up change once fava2 has an HTTP door.
3. **Two doors to every account transition.**
   - **Evidence.** `Fava` forwards account methods (`log_in`, `switch_account`, `log_out`, `current_account`, `account_state`, `add_account`, `add_signer`, `replace_signer`, `remove_account`, `select_account`, `clear_current_account`, `can_sign_as`) beside `Fava::accounts()`, under two name sets: `switch_account` and `select_account` both call `Accounts::select_account`, `log_out` and `remove_account` both call `Accounts::remove_account`, and `log_in` is two commits (`grep -n -E "pub fn (log_in|switch_account|log_out|select_account|remove_account)\(" crates/fava/src/lib.rs` finds all five).
   - **Not this change's job.** The REPL calls `Accounts` only, so it works with the passthroughs present or gone. Deleting them, adding `Accounts::log_in` as one commit and deleting `Accounts::replace_signer` and `Accounts::current_account` would be a separate change. That change does not exist (`ls openspec/changes` lists only this one), and nothing here waits for it.
4. **Waiting on a live value or a publication is left to every caller.**
   - **Evidence.** `Live<T>` offers `snapshot`, `revision`, `level`, `changes`, `changed`, `is_closed`, with no wait-until (`grep -n -E "pub (async )?fn (wait_for|wait_settled)" crates/fava-live/src/lib.rs crates/fava-publications/src/lib.rs` prints nothing, and the same pattern with `changed` in place of the two names finds both). `PublishArgs` and `ReadArgs` would be the ninth and tenth hand-written loops (DX notes, "every e2e app hand-writes its own wait loop").
   - **Not built here.** A fava2 wait primitive is its own change. When it lands it migrates these two call sites with every other.
5. **After shutdown, an account transition panics and poisons the accounts lock, and signing does not refuse.**
   - **Evidence.**
     - `Accounts::commit` expects the live value open (`.expect("Accounts live value remains open while its owner exists")`), and `Owner::shutdown` closes it while the owner still exists.
     - `mutate` takes the state lock and calls `commit` inside it, and checks no shutdown flag: `grep -n -E "is_shutdown|shutdown\.load" crates/fava-accounts/src/lib.rs` finds the flag read in other functions, none inside `mutate`.
     - `AccountError` holds only `UnknownAccount` and `SignError` has no `Closed` variant (`grep -n "Closed" crates/fava-accounts/src/lib.rs` prints nothing).
     - Any transition that commits panics after shutdown: `select_account` of a known account that is not current, `remove_account`, `add_account`, `add_signer`, and `clear_current_account` with an account current.
   - **Not this change's job.** Refusing with `Closed` is fava2's change. The REPL asks for no transition after `/shutdown`, requires none to refuse, and lists this as a finding. A person who types one at the prompt sees the panic.

### 11. The existing apps: `live-identities` is absorbed, the rest stay

- **`live-identities` is deleted by this change** (task 2.4), once `scripts/watch.txt` and `scripts/profile.txt` pass. It is the account vertical's REPL written by hand, so building `account` beside it would give one vertical two apps.
- **Every command it takes, and its account-app line:**

  | `live-identities` input or output (`examples/e2e/live-identities/src/main.rs`) | Account app |
  | --- | --- |
  | `new alice` (`:146-166`): generate, attach, do not select | `$alice = /key generate`, then `/account add-signer $alice.secret_key` |
  | `new alice` twice: `identity already exists` (`:151-158`) | none: names are variables, and `$alice = …` replaces the value |
  | `select alice` (`:167-173`) | `/account select $alice.public_key` |
  | `select nobody`: `unknown identity` (`:99-106`) | `/account select $nobody.public_key` fails naming `$nobody` |
  | `clear` (`:174`) | `/account clear-current` |
  | `remove alice` (`:175-187`) | `/account remove $alice.public_key` |
  | `sign alice hello` (`:188-209`) | `$e = /account sign hello --as $alice.public_key` |
  | `signed name=alice event_id=… published=false` (`:200`) | `$e.id`, `$e.author`; not published is proven by "A signed event is not published" |
  | `list` (`:210-213`) | `$l = /account list` |
  | `snapshot revision=N current=alice` (`:34-37`) | `$l.revision`, `$l.current` (always `npub`, compared by `/expect`) |
  | `identity … public_key=… can_sign=…` (`:43-48`) | `$l.accounts.N.public_key` and the signer field of decision 12 |
  | `unchanged revision=N` (`:229-232`) | two `/account list` results, `/expect $after.revision $before.revision` |
  | readers `one` and `two` (`:13`, `:118-125`) | `$one = /account watch`, `$two = /account watch` |
  | a reader's render after a wake (`:74-77`) | `$c = /account changed $one.watch` |
  | `reader=… closed revision=… identities=…` (`:78-90`) | after `/shutdown`, `/account changed $one.watch` returns `closed: true` with the final `revision` and `accounts` |
  | `help` (`:214-221`) | `/help` |
  | `quit` (`:222`) | end of input; `/shutdown` stops the app and keeps reading |
  | `error: unknown command` (`:223-226`) | clap's unknown-subcommand error |

- **Every claim it makes, and the scenario that proves it** (`account-app` spec):

  | Claim (`README.md`, tests) | Scenario |
  | --- | --- |
  | observes the complete Accounts level | "Two watches see a burst of transitions" |
  | two independent readers, each rendering its own snapshot | same: each watch returns revision 6 on its own `changed` |
  | bursts may coalesce | same: one `changed` after six transitions |
  | an idle reader sees an added account (`:327-357`) | "A watch sees an added account" |
  | attaching a signer does not select it | "Adding a signer does not select it" |
  | selecting the current identity leaves the revision unchanged | "Selecting the current account changes nothing" |
  | removal | "Removing the current account clears it" |
  | closure reported once; the final snapshot stays readable | "Shutdown closes every watch once" |
  | `sign` creates a real signed event and does not publish it | "Signing as another account" and "A signed event is not published" |
  | never prints secret keys | tasks 1.8, 2.2 and 2.3 assert no `nsec1` on either stream |

- **What it proves weakly today, and the scripts fix:**
  - **no test runs `remove` or checks the unchanged revision:** `sed -n 261,358p examples/e2e/live-identities/src/main.rs | grep -c -E 'remove|unchanged'` prints 0;
  - **`published=false` is a string the app prints itself** (`:200`), and its test checks that string (`:309`);
  - **`readers_progress_while_command_input_remains_open_and_idle` gives no command input:** `sed -n 327,357p … | grep -c -E 'run\(|Input::Line'` prints 0;
  - **the binary is never run:** the directory has no `tests/` (`ls examples/e2e/live-identities` lists `BUILD.bazel`, `Cargo.toml`, `README.md`, `src`), and `sed -n 261,358p … | grep -c -E 'main\(|read_stdin'` prints 0;
  - **it never touches `fava`:** `git grep -n -E "\bfava::|use fava::|fava\.workspace" -- examples/e2e/live-identities` exits 1. The account app goes through `Fava` and `Accounts`.
- **Claims that do not carry over, and why:**
  - **"never … performs network I/O"** describes that app, not the account vertical, whose `/profile` and `/relay-list` talk to named relays. `accounts.txt` and `watch.txt` name no relay, which is not a network check.
  - **"Blocking stdin runs on a dedicated thread, so it cannot stall either observer":** watches are read by commands, not by background tasks. The dedicated input thread is kept (decision 7); no script can observe it.
  - **"a snapshot may repeat a revision already read"** allows something; it promises nothing to prove.
  - **"Two independently attached `Live<AccountsSnapshot>` readers await `changed()` … without a command-to-render barrier", and "Each reader reports closure only when `changed()` returns `Closed`"** (`README.md`; `src/main.rs:74-92`). A line-at-a-time script cannot show a waiter parked in `changed()`, because a watch whose change has not been read returns at once. fava-live's own tests prove both:
    - `captured_levels_pair_each_value_with_its_exact_revision` (`crates/fava-live/src/lib.rs`) waits in `changed()` across 10 000 commits from another thread and a close, and reads a closed final level;
    - `closed_result_follows_readable_closure_and_registration_release` (same file) keeps a `changed()` pending while closure is in progress, then gets `Err(Closed)` once it completes.
- **The other eight stay as they are:** fixture tests of specific contracts, in `//:all`. Each moves into its vertical's REPL when that vertical exists, one app per change, and is deleted in that change only once the REPL's scripts exercise every public API its README lists.
- **Next candidate: `publish-as-account`**, into the account app. Not here: the first command set does not cover temporarily unavailable signers (`examples/e2e/publish-as-account/main.rs:44-60`, whose shape depends on the parked signer work), signed events by authors absent from Accounts, or relay AUTH.
### 12. The signer fact `/account list` shows is today's `can_sign`

- **Parked, not open.** Signer encryption and NIP-46 are parked; no change exists that rewrites the signer fact (`ls openspec/changes` lists only this one). Nothing here depends on one.
- **The field.** Each account in `/account list`, `watch` and `changed` is `{ public_key, can_sign }`, from `Account::can_sign()`.
- **The refusal** for signing as an account with no available signer is today's `SignError::SignerUnavailable`, whose `Debug` form names it.
- **Migration.** If a later change reshapes the signer fact, it migrates the one place the REPL reads it (`AccountCommand`'s account rendering) and the `can_sign` and `SignerUnavailable` lines of the `account-app` spec, like any example caller.

### 13. Two parts, in build order

- **Why two.** The engine is the larger, riskier piece and proves itself with a first cut of the account app; the rest of the account app, the relay commands and the deletion of `live-identities` follow on the same engine. Neither part waits for another change: every fava2 call either part makes exists on master (Context, decision 9).
- **Part 1** (group 1 of the tasks). **Part 2** (groups 2 and 3) starts after part 1's checks pass.
- **What each piece needs from fava2:**

  | Piece | fava2 on master |
  | --- | --- |
  | `line`, `output`, modes, prompting, `/expect`, `/expect-failure`, `/help`, the deadline | none |
  | `/key generate` | none: `nostr::Keys` |
  | the owned `Fava` | `Fava::new(accounts, events, publications)` over `SqliteEventStore` and `MemoryPublicationStore`, as `examples/e2e/reactive-feed/main.rs` builds it |
  | `/shutdown`, end of input | `Fava::shutdown(&self)`, which shuts `Accounts` down |
  | `/account add-signer`, `add`, `select`, `clear-current`, `remove` | `Fava::accounts()`, `Accounts::{add_signer, add_account, select_account, clear_current_account, remove_account}` |
  | `/account list`, `watch`, `changed` | `Accounts::live`, `Live::{level, changed}`, `Level::{value, revision, is_closed}` |
  | `/account sign` | `Fava::scoped`, `FavaHandle::sign` |
  | `/profile`, `/relay-list`, `PublishArgs`, `ReadArgs` | `Fava::scoped`, `FavaHandle::{publish, subscribe}` |

- **How the engine holds `Fava`.** It owns the `Fava` it builds (decision 7) as a private field of `Session`. Part 1's commands all live in `e2e-repl`, so none needs a public accessor, and none exists. `Session::fava()` becomes public in part 2, with `/profile` as its first caller outside the crate.
- **Public surface.** Part 1: `run`, `Commands`, `Session`, `Output`, `Secret`, `CommandError`, `KeyCommand` and `AccountCommand`, with no `args` module. Part 2 only adds `Session::fava`, `PublishArgs` and `ReadArgs`, whose first outside callers are `/profile` and `/relay-list`; nothing from part 1 is renamed or replaced. `Session::{add_watch, watch, remove_watch}` stay crate-private: their only callers are `/account watch` and `/account changed`, in the same crate, in both parts.
- **The first vertical is the account app's first cut:** `examples/e2e/account`, binary `account`, with `/key generate` and `/account add-signer|add|select|list|watch|changed`. It exercises every engine piece: binding and secrets (`add-signer`), a required argument prompted or failed (`select`), a fava2 error named (`UnknownAccount`), account watches kept by number (`watch`, `changed`), and `/shutdown` with closure read after it.
  - **Not an engine self-test app.** Its only callers would be tests, and tests never justify public API.
  - **Not `/key` alone.** `/key generate` takes no required argument, uses no fava2 surface and holds nothing, so prompting, account watches and `/shutdown` would have no caller.
  - **The account calls are the final door.** `Accounts` is what every `/account` command calls, under the same method names, in both parts.
- **What waits for part 2:**
  - `sign` and the signer field's scenarios sit with the scripts that need a second account and an event;
  - `/profile`, `/relay-list`, `PublishArgs` and `ReadArgs` need the fixture relay and `Fava::scoped` scopes;
  - `clear-current` and `remove` need nothing new, but every scenario that proves them signs or lists signers, so they arrive with those.
- **Two account apps for a while.** `live-identities` stays until task 2.4, because part 1 cannot prove its signing claim. Part 1 claims none of its claims.

## Risks / Trade-offs

- **[A transition after `/shutdown` panics and poisons the accounts lock (decision 10.5)]** → No script asks for one. A person who does sees the panic, which is fava2's finding to fix, not the REPL's.

- **[clap's value-validation errors quote the rejected text, which would print a mistyped secret]** → The `Secret` value parser's error carries no input, and the engine renders errors for `Secret` arguments from the argument name alone. Tested by the rejected-secret scenario.
- **[Computing missing arguments by hand could disagree with clap]** → It runs only after clap has already reported `MissingRequiredArgument`, and no command declares argument groups or conditional requirements. A unit test covers a positional and an option.
- **[A 30 s deadline is too short on a loaded CI host]** → The ordinary fixture answers on loopback in milliseconds. Nextest's 360 s and the supervisor's 300 s stay the outer bounds.
- **[A cache-off read in the process that published might not see the relay's copy of an event it already accepted]** → That would be a fava2 defect in the one event level or scopes: a cache-off subscription must show what its relays return. The scenario "The relay holds the profile" fails loudly and becomes a fava2 finding, not a REPL change.
- **[reedline 0.51.0 needs one networked fetch]** → Recorded in task 1.2, as for `rusqlite` and `imbl`. Every later gate runs offline.
- **[`/profile set` replaces the whole profile]** → Stated in the spec. Merging needs a read first and belongs to a later command.
- **[`/account changed` with no pending change waits out the deadline]** → Scripts call it only after a transition they made. A person who calls it early gets the deadline error and the next prompt.
- **[Revision literals in `watch.txt` depend on a fresh process]** → Each script runs in its own process, starting at revision 0 (Context). A transition added to the script changes the literals after it, and the script fails loudly.
