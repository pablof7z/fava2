> Reconciled with `separate-relay-event-ownership`: type aliases no longer carry
> an event-store parameter, and publish results expose destinations and answers
> rather than retained delivery records.

## Context

See proposal.md for the user's direction. Part 1 is built on today's HEAD (decision 13); the fava2 surface below is what part 2 is built on. State the design depends on:

- **`examples/crates/e2e-support`** owns relay fixtures only: `live/run-supervised.py`, the fixture scripts, and the `nip01-wire` helper. The helper's modes are `verify|sign-auth|pubkey|nsec` (`src/bin/nip01_wire.rs:35`). The crate has no library (`src/` holds only `bin/`).
- **Fixture launch.** The supervisor starts relays, runs one app command after `--`, then tears the relays down. It injects `FAVA_E2E_RELAY_URL` for the `ordinary` profile (`run-supervised.py:621`), and never sets the app's stdin (`grep -n stdin run-supervised.py` is empty), so a test can pipe a script through it.
- **fava2 surface.** After `scoped-operations`, the app surface is `View::scoped(impl Into<Live<Scope>>)` with `Scope::{new, account, cache, relays, relay_set, exclusive}` (`openspec/changes/scoped-operations/design.md` decisions 1, 2, 2a, 9).
  - **`Fava` and `View`.** The app's `Fava` (from `Fava::new`) keeps only `Drop`, `shutdown` and `routers`, and derefs to a `View`. `View` is `Clone`, carries every operation, and `scoped` returns one.
  - **Operations.** `View::{sign, publish, subscribe}` read the view's scope; `with_account`, `to`, `Request::from` and `only_from` are gone.
  - **Routing default.** An unset `relays` field means "relays used, chosen by routing".
  - **After shutdown,** a view's operations fail with `Closed` (`scoped-operations/design.md:140`).
- **The accounts door.** `View::accounts()` returns the plain `Accounts` (`scoped-operations/design.md:111`, `:123`). After the widened `one-door-per-account-transition` it is the only door to account transitions:
  - the twelve `Fava` account forwarders are deleted (`crates/fava/src/lib.rs:113-150`: `log_in`, `switch_account`, `log_out`, `current_account`, `account_state`, `add_account`, `add_signer`, `replace_signer`, `remove_account`, `select_account`, `clear_current_account`, `can_sign_as`), and none is added to `View`;
  - `Accounts::log_in(signer)` attaches and selects in one commit (today `Fava::log_in` is `add_signer` then `select_account`, `:113-117`);
  - `Accounts::replace_signer` (`crates/fava-accounts/src/lib.rs:503-521`) and `Accounts::current_account` (`:450-452`) are deleted; `add_signer` already reattaches (`:478`), and `snapshot().current()` is the current account;
  - `View::sign` stays, because it reads the scope.
  Neither this change nor `signer-encryption` exists yet (`ls openspec/changes`).
- **Live accounts.** `Accounts::live()` (`crates/fava-accounts/src/lib.rs:455-457`) attaches an independent cursor. `Live::level()` (`crates/fava-live/src/lib.rs:557`) reads value, revision and closure as one `Level` (`:356-376`). `Live::changed()` (`:577-582`) returns `Closed` once the producer closes, and closure is readable before a waiter sees `Closed` (`:312-316`). A new value starts at revision 0 (`:201`), and `Accounts::new` commits nothing (`crates/fava-accounts/src/lib.rs:418-428`).
- **Transitions that change nothing commit nothing.** `select_account` of the current account and `clear_current_account` with none current return before `commit` (`:554-556`, `:565-567`), so the revision does not move. `remove_account` clears the current account when it names it (`:535-537`).
- **Shutdown closes the accounts value.** `Fava::shutdown` shuts `Accounts` down (`crates/fava/src/lib.rs:204-221`), and `Owner::shutdown` closes the live value (`crates/fava-accounts/src/lib.rs:922`). The final snapshot stays readable. Today neither a transition nor `Accounts::sign` checks for shutdown, and a transition that commits afterwards panics while holding the state lock (decision 10.5).
- **Relay answers.** A subscription's `Results.relays[url].eose` says a relay has sent EOSE for every REQ the subscription holds there, and `closed` holds its CLOSED message (`crates/fava-subscriptions/src/lib.rs:268-291`).
- **Terminal publications.** A publication is terminal only for explicit destinations (`crates/fava-publications/src/lib.rs:773-776`).

## Goals / Non-Goals

**Goals:**
- the engine the account app needs now, shaped so the next vertical adds only its domain commands;
- one account app: `live-identities` is absorbed and deleted, and every claim it makes is proven by a script;
- every scenario in both specs checked by a checked-in script or a unit test, with no pty.

**Non-Goals:**
- routed publishing, routers, NIP-42 authentication: the REPL's `Fava` installs no routers and declines AUTH;
- contacts and NIP-05 in this first cut. Both are owed to the account app as follow-up changes: contacts land after `nip51-lists`, and NIP-05 after `http-requests` (decision 10);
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
    - the one `Fava` it assembles and owns, and, from part 2, the `View` its commands reach through `Session::view`.
  - **Why it sits beside `e2e-support`:** it is the second example-only shared crate. `e2e-support` stays the fixture owner, because launching relays and driving an app are different jobs.
  - **One crate, not one per concern** (the user's 2026-08-28 question). Every piece is used only by an app, and always together; separate `login`, `render` and `replay` crates would each have the same single consumer.
  - **"Replay"** is running recorded command lines, which scripted mode does. The account app needs no event replay, so none is built.
- **`examples/e2e/account`** (package `fava2-account`, binary `account`) holds only the account vertical's own commands: `/profile`, `/relay-list`.
- **Nothing lives in fava2.** No crate under `crates/` depends on either crate, and no fava2 API is added for the REPL. Where the REPL needs something fava2 lacks, it is decision 10's finding, not REPL code.

### 2. reedline + clap still fit

Re-checked on 2026-09-14 against the crates.io index cache and `~/.cargo/registry/cache`:

| Crate | Latest | Cached | Role |
| --- | --- | --- | --- |
| `clap` | 4.6.6 | yes, with `clap_builder` 4.6.6, `clap_derive` 4.6.4, `clap_lex` 1.1.0, `anstream` 1.0.0, `anstyle` 1.0.14, `strsim` 0.11.1, `heck` 0.5.0 | turns one command's words into the command's typed arguments, and supplies `/help` |
| `reedline` | 0.51.0 | no: 0.49.0 is cached. 0.51.0's own crate and its new `itertools ^0.15` are not; its other direct dependencies are (`crossterm` 0.29.0, `nu-ansi-term` 0.50.3, `strum` 0.28.0, `thiserror` 2.0.19+, `unicode-segmentation` 1.13.3, `unicode-width` 0.2.2, `unicase` 2.9.0, `fd-lock` 4.0.4, `strip-ansi-escapes` 0.2.1, `chrono`) | line editing and session history, interactive mode only |
| `crossterm` | 0.29.0 (reedline's own) | yes | reading a secret prompt with echo off |

- **Locked today.** At `ef6e1f5`, `Cargo.lock` holds `clap` 4.6.6 only as a dependency of the `nostr-rs-relay` fixture (`Cargo.lock:648`, `:2658`). `event-cache-stores` moves that fixture out of the root Cargo graph, so after it `clap` enters the root graph through `e2e-repl` alone. `grep -n 'name = "reedline"\|name = "crossterm"' Cargo.lock` is empty, and no manifest or source names `clap` or `reedline`.
- **Pins.** Pin the latest, as `rusqlite` and `imbl` were: `clap = { version = "=4.6.6", features = ["derive"] }`, `reedline = { version = "=0.51.0", default-features = false }`, `crossterm = "=0.29.0"`.
- **One networked fetch.** It adds the missing `.crate` files for Cargo and Bazel. After it, `--offline` and `--repository_disable_download` hold.
- **reedline's `sqlite` feature stays off.** It would pull `rusqlite/bundled` next to `fava-event-store-sqlite`'s, and history lives in memory anyway.
- **Bazel resolution.** All three resolve through the existing `crate.from_cargo(name = "crates", cargo_lockfile = "//:Cargo.lock", manifests = ["//:Cargo.toml"])` (`MODULE.bazel:55-59`), with `clap_derive` via `all_crate_deps(proc_macro = True)`. No new repository is needed.
- **Why they still fit.**
  - `Reedline::read_line` is blocking. It runs on a dedicated thread, as `live-identities` does for stdin (`src/main.rs:242-257`).
  - clap parses a word list with no binary name.
  - A script never constructs reedline, so scripted runs need no terminal.

### 3. The line grammar and the binding form

```text
# a comment
$bob = /key generate
$me = /account log-in $bob.secret_key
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
/// fava2's `View` over the memory stores the REPL assembles.
pub type View = fava::View<MemoryPublicationStore>;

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
    /// The view over the app's `Fava` (part 2).
    pub fn view(&self) -> &View;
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
    Account(e2e_repl::AccountCommand), // /account log-in|add-signer|add|select|clear-current|remove|list|watch|changed|sign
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
- **Why `&mut Session`, not `&View`:** `/account watch` needs somewhere to keep its watch (decision 7). One line runs at a time, so the session is borrowed mutably for that line only.
- **Visibility.** `Session::view` is public from part 2, when `View` exists and `/profile` calls it. `add_watch`, `watch` and `remove_watch` are crate-private: `/account watch` and `/account changed` are their only callers (decision 13).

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

- **The `Fava`.** `e2e_repl::run` builds and owns one `Fava` with memory stores and the WebSocket transport, through `Fava::new` as it stands when built: today's `Fava::new(accounts, events, publications)` in part 1, reshaped by the changes part 2 waits for as they land (decision 13). It installs no routers and declines AUTH.
  - **Commands reach it through the session.** In part 1, the engine's own commands reach it through `Session`'s private field. In part 2, `Session::view()` returns `&fava`, which coerces to `&View` through the deref.
  - **Input.** Both `Input` implementations read on a dedicated thread, so fava2's own tasks keep running while a line is awaited. This keeps what `live-identities`' stdin thread does (`src/main.rs:242-257`). The thread reads one line per engine request, prompt answers included (decision 5).
- **Account watches.** `/account watch` gives the `Live<AccountsSnapshot>` from `accounts().live()` to `Session::add_watch`, which stores it in `watches` under `last_watch + 1`. Numbers start at 1, count up, and are never reused, so a removed number never reaches a newer watch. The result carries that number as `watch`. `/account changed` reads it with `Session::watch` and calls `Session::remove_watch` once the level is closed. A number with no watch fails the line naming the number.
  - **Why a number in a field.** A variable binds a whole result, and records are not arguments (`e2e-repl` spec). So a watch is passed as a scalar field, `$w.watch`, and `Output` needs no handle variant.
  - **Only account watches are kept.** Every subscription and publication handle is dropped before its command returns.
  - **Why no general handle store.** Account watches are the only thing either part keeps across lines. A vertical that must keep something else, such as a feed's subscription, adds its own map in its own change; a type-erased store checked by type would be generality no command here uses.
- **`/shutdown`** is a built-in. It awaits `Fava::shutdown` and returns `null`.
  - **After it,** lines still run and account watches stay kept, so closure can be read. `/account changed` returns the final level with `closed: true`, and `/account list` reads the final snapshot.
  - **A closed owner refuses.** A line that asks a closed owner to change state or do work fails naming `Closed`, and the session reads the next line. Examples: `/account select` of a known account that is not current, `/account sign`, a publish, a subscription (`scoped-operations/design.md:140`). `Accounts` refuses its own transitions and `Accounts::sign`, and `View::sign` returns that refusal unchanged, because the refusal belongs to the owner that closed. Today neither refuses (decision 10.5); part 2 depends on that fix (task 2.1).
  - **End of input** drops every account watch, then awaits `Fava::shutdown` unless `/shutdown` already did. A person ends a session with end of input (Ctrl-D).
  - **Why in the engine.** Every vertical has to prove that its owners close. One built-in serves them all, and no app writes its own quit.
- **`PublishArgs`** (clap `Args`): `--relay <url>` (one or more, required) and `--as <public_key>`. It publishes a builder through `view.scoped(Scope::new().relay_set(relays)[.account(key)]).publish(builder)`.
  - **Waiting.** It awaits `Publication::changed()` until `current().is_terminal()`, then renders `event_id`, `accepted` (`all_destinations_accepted()`), `destinations`, and actual `answers` as `{ relay, accepted, message }`. Unanswered destinations are derived by set difference.
  - **Why `--relay` is required:** with no routers, a routed publication never becomes terminal (`crates/fava-publications/src/lib.rs:773-776`).
  - **This change lands before `publication-settled`.** That queued change replaces `is_terminal()` with `is_settled()` and lists this wait among its callers (DX notes, publication-progress). When it lands, it migrates this wait, drops the `--relay` requirement, and edits the `account-app` requirement "Publishing commands write to the named relays and return every answer" with it. Waiting for it would hold the account app on routed publishing, which the app does not use.
- **`ReadArgs`** (clap `Args`): `--relay <url>`... and `--no-cache`.
  - **With relays.** It subscribes through `view.scoped(Scope::new().relay_set(relays)[.cache(false)])`. It awaits `Live<Results>::changed()` until every named relay has `eose` or `closed`, then reads the newest matching event.
  - **Without relays.** It subscribes through `Scope::new().relays(false)[.cache(false)]`, so no routing is consulted. It reads the snapshot at once.
  - **`--no-cache` with no relays** reads nothing and returns `null`. That is the scope's meaning, not an error.
  - **After returning,** the subscription is dropped, so no relay work outlives the command.
- **The command deadline.** 30 s wraps every command in `tokio::time::timeout`. It is the REPL's own promise that neither a person nor a script ever waits unbounded on one line, whatever the command does. `/account changed` waits under it like any command, so a script calls it only after a transition it made.
- **The two waits** call `changed()`, the primitive fava2 designed for waiting. They are the loop shape the DX notes want owned by fava2 (`Live::wait_for`, `Publication::wait_settled`), queued in decision 10.4. That change migrates these two call sites with every other. `/account changed` is one `changed()` call, not a loop, so it is not a third.

### 8. `/profile` and `/relay-list`

- **`/profile set`** builds a `nostr::Metadata` from the given fields and publishes `EventBuilder::new(Kind::Metadata, metadata.as_json())` through `PublishArgs`.
  - **Replace, not merge.** Merging with a relay's profile would need that profile read first, a second command's job. `set` publishes exactly what it is given.
- **`/profile show`** subscribes to `Filter::new().kind(Kind::Metadata).author(key)` through `ReadArgs`. It decodes the newest `Match`'s content with `Metadata::from_json`.
- **`/relay-list set`** builds NIP-65 `r` tags with nostr's `nips::nip65` types. No marker when a URL is both read and write. No URLs publishes an empty list, which is a real NIP-65 meaning.
- **`/relay-list show`** reads kind 10002 the same way, decodes each tag with `Nip65Tag`, and sorts by URL. A `Match` can be unsigned, so decoding reads tags, not an `Event`.

**Why the relay proof is a cache-off read.** The user asked to "inspect relay events/state independently". Here that is `/profile show --relay R --no-cache`: a new subscription that neither reads nor writes the cache.
- **What it can show.** Only events the relay returns to its REQ. Events this process accepted earlier reach only watches open at the time, and are not replayed into a new cache-off watch.
- **Why not a wire-level check.** `nip01-wire` has no REQ mode, and the supervisor tears the relay down when the app exits, so a check from outside the app would need a new supervisor hook. That hook is not built here.
- **If the claim fails,** the scenario "The relay holds the profile" fails, and it becomes a fava2 finding (Risks).

**Why "signed, not published" is a profile read.** `/account sign --kind 0` signs a profile without publishing it. `/profile show` with no relay then shows no publication or accepted event in this process, and `/profile show --relay R --no-cache` shows the relay never received it. That replaces `live-identities`' `published=false`, a string the app printed itself (`src/main.rs:200`).

### 9. The first command set, by fava2 surface

Every `/account` command reaches `Accounts` through `View::accounts()` and uses no `Fava` account forwarder (Context).

| Command | Crate | fava2 surface (after `scoped-operations`, `signer-encryption` and the widened `one-door-per-account-transition`) |
| --- | --- | --- |
| `/key generate` | e2e-repl | none: `nostr::Keys`, NIP-19 |
| `/account log-in` | e2e-repl | `View::accounts`, `Accounts::log_in`, `fava_signer_local::LocalSigner::new` |
| `/account add-signer` | e2e-repl | `View::accounts`, `Accounts::add_signer`, `LocalSigner::new` |
| `/account add` | e2e-repl | `View::accounts`, `Accounts::add_account` |
| `/account select` | e2e-repl | `View::accounts`, `Accounts::select_account` |
| `/account clear-current` | e2e-repl | `View::accounts`, `Accounts::clear_current_account` |
| `/account remove` | e2e-repl | `View::accounts`, `Accounts::remove_account` |
| `/account list` | e2e-repl | `View::accounts`, `Accounts::live`, `Live::level`, `Level::{revision, value}`, `AccountsSnapshot::{current, accounts}`, `Account::public_key`, and the signer fact of decision 12 |
| `/account watch` | e2e-repl | the `/account list` surface, `Session::add_watch` |
| `/account changed` | e2e-repl | `Live::{changed, level}`, `Level::{revision, value, is_closed}`, `Session::{watch, remove_watch}` |
| `/account sign` | e2e-repl | `View::scoped`, `Scope::account`, `View::sign` |
| `/shutdown` | e2e-repl (built-in) | `Fava::shutdown` |
| `/profile set`, `/relay-list set` | account | `View::scoped`, `Scope::{account, relay_set}`, `View::publish`, `Publication::{changed, current}`, `PublicationState::{is_terminal, all_destinations_accepted, destinations, answers, event}`, `Sent` |
| `/profile show`, `/relay-list show` | account | `View::scoped`, `Scope::{relay_set, relays, cache}`, `View::subscribe`, `Subscription::live`, `Live::{snapshot, changed}`, `Results::{events, relays}`, `RelayReply::{eose, closed}`, `Match::{pubkey, created_at, content, tags}` |

- **Names.** Each `/account` command is its `Accounts` method's name without `_account`, in kebab case: `log-in` (`log_in`), `add-signer` (`add_signer`), `add` (`add_account`), `select` (`select_account`), `clear-current` (`clear_current_account`), `remove` (`remove_account`). One vocabulary from fava2 to the command line, so `switch` and `log-out` are not used.
- **`watch` and `changed`** are the plain words for "keep watching" and "wait for the next change", matching `Live::changed`.
- **`/account list` reads one `Level`,** so `revision`, `current` and `accounts` come from the same commit. The widened change deletes `AccountsRevision`; the revision is the live value's.
- `/key` and `/account` live in `e2e-repl` because every vertical needs to log in and sign. The account app is where they are proven end to end.

### 10. DX findings: commands left out, and what they need

Each finding carries the search that proves it.

1. **Contacts: owed to the account app, after `nip51-lists`.**
   - **Evidence.** `fava_follows::follow(base: &Match, keys)` and `unfollow` edit an existing list (`crates/fava-follows/src/lib.rs:50`, `:70`); nothing builds a list for an account that has none. `git grep -n '\(^\|[^_a-z]\)\(follow\|unfollow\)(&' -- examples crates ':!crates/fava-follows'` finds only `examples/e2e/replaceable-update/src/main.rs:173` and `:258`. That app first builds and publishes a kind 3 by hand (`:156-170`). A fresh REPL key has no list, so `/follows add` would have to build one in app code.
   - **Fix, queued.** `nip51-lists` replaces `follow-without-list` (capability notes). `fava_lists::own_list(view, coordinate)` always yields a `List`, with no base when none exists, and `fava_lists::add` starts the list from it. It is not built: `git grep -n "fava_lists\|fava-lists" -- crates examples` exits 1.
   - **Owed to the account app.** Contacts are in the user's scope for this vertical. `/follows add|remove|show` return as a follow-up change to the account app, landing after `nip51-lists`.
2. **NIP-05: owed to the account app, after `http-requests`.**
   - **Evidence.** `git grep -n -i 'nip05\|nip-05\|nip_05' -- crates examples` is empty. nostr 0.45.3 verifies a fetched `nostr.json` (`nips::nip05::verify_from_json`), but fetching it is an HTTPS GET to the identifier's domain. fava2's only I/O seam, `Transport`, fetches only a relay's NIP-11 document (`crates/fava-relay/src/transport.rs:52-54`, `fn document(&self, relay: RelayUrl)`).
   - **Decided.** fava2 owns HTTP, through `View::http_get(url, accept)` in the queued `http-requests` (capability notes). It is not built: `git grep -n "http_get" -- crates examples` exits 1.
   - **Owed to the account app.** NIP-05 is in the user's scope for this vertical ("signer/account lifecycle, profile metadata, contacts, relay lists, NIP-05, and account-owned lists/state where actually supported"). It returns as a follow-up change to the account app over `View::http_get`, landing after `http-requests`.
3. **Two doors to every account transition.**
   - **Evidence.** `Fava` forwards twelve account methods (`crates/fava/src/lib.rs:113-150`) beside `Fava::accounts()` (`:110-112`), under two name sets. `Fava::switch_account` and `Fava::select_account` both call `Accounts::select_account` (`:118-120`, `:142-144`). `Fava::log_out` and `Fava::remove_account` both call `Accounts::remove_account` (`:121-123`, `:139-141`). `Fava::log_in` is two commits (`:113-117`). `scoped-operations` keeps `View::accounts()` (`design.md:111`, `:123`), so any forwarder moved to `View` leaves two doors there.
   - **Fix.** `Accounts`, reached through `View::accounts()`, is the only door. Delete the twelve forwarders and add none to `View`. Add `Accounts::log_in(signer)` as one commit. Delete `Accounts::replace_signer` and `Accounts::current_account`.
   - **Queue as** `one-door-per-account-transition`, widened (DX notes, run 9). Part 2 depends on it: every `/account` command is specified against `Accounts`.
4. **Waiting on a live value or a publication is left to every caller.**
   - **Evidence.** `Live<T>` offers `snapshot`, `revision`, `level`, `changes`, `changed`, `is_closed` and `retain_registration` (`crates/fava-live/src/lib.rs:544-598`), with no wait-until. `git grep --untracked -n -E "Live::wait_for|wait_settled|is_settled|fn wait_for\(|Publication::wait" -- openspec/changes ':!openspec/changes/archive' ':!openspec/changes/e2e-account-repl'` exits 1: no change proposes one. `PublishArgs` and `ReadArgs` would be the ninth and tenth hand-written loops (DX notes, "every e2e app hand-writes its own wait loop").
   - **Fix.** `Live<T>::wait_for(predicate)` and `Publication::wait_settled()`, with every caller migrated. `wait_settled` waits on `is_settled()`, which the queued `publication-settled` puts in place of `is_terminal()`.
   - **Queue as** `live-wait-for`. Order: `stop-publishing` → `publication-settled` → `live-wait-for` (DX notes, run 4). This change lands before `publication-settled` (decision 7), and its two waits migrate with those changes.
5. **After shutdown, an account transition panics and poisons the accounts lock, and signing does not refuse.**
   - **Evidence.**
     - `Owner::shutdown` closes the accounts value while the owner still exists (`crates/fava-accounts/src/lib.rs:922`). `Value::replace` on a closed value returns `Err` (`crates/fava-live/src/lib.rs:284-286`), and `Accounts::commit` expects it open (`crates/fava-accounts/src/lib.rs:889-895`).
     - `mutate` (`:870-887`) checks no shutdown flag: `git grep -n "is_shutdown\|shutdown.load" -- crates/fava-accounts/src/lib.rs` finds `:698`, `:719-720`, `:766`, `:783` and `:846`, none inside it. It calls `commit` while holding the state lock (`:871-879`), so the panic poisons the lock. Every later `mutate` and `Accounts::sign` then panics at `.expect("Accounts lock poisoned")` (`:877`, `:636`).
     - `Accounts::sign` (`:625-658`) checks no shutdown flag either: before any poisoning, it signs after shutdown.
     - Any transition that commits panics: `select_account` of a known account that is not current, `remove_account`, `add_account`, `add_signer`, and `clear_current_account` with an account current.
     - `scoped-operations` says a view's operations after shutdown fail with `Closed` (`design.md:140`).
   - **Fix.** After shutdown, every transition and `Accounts::sign` refuse with `Closed`, as `AccountError::Closed` and `SignError::Closed`. `View::sign` returns `SignError::Closed` unchanged.
   - **Conflict with the widened change.** It planned plain return values for `log_in(signer) -> PublicKey`, `add_signer(signer) -> PublicKey` and `add_account(public_key)` (DX notes, run 9), because today nothing makes them fail. `Closed` does, so all three must return `Result`. `clear_current_account` returns `()` today (`:563`) and needs the same.
   - **Queue as** a fold into `one-door-per-account-transition`, widened. Part 2 depends on it (task 2.1).

### 11. The existing apps: `live-identities` is absorbed, the rest stay

- **`live-identities` is deleted by this change** (task 3.4), once `scripts/watch.txt` and `scripts/profile.txt` pass. It is the account vertical's REPL written by hand, so building `account` beside it would give one vertical two apps.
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
  | never prints secret keys | tasks 1.8, 3.2 and 3.3 assert no `nsec1` on either stream |

- **What it proves weakly today, and the scripts fix:**
  - **no test runs `remove` or checks the unchanged revision:** `sed -n 261,358p examples/e2e/live-identities/src/main.rs | grep -c -E 'remove|unchanged'` prints 0;
  - **`published=false` is a string the app prints itself** (`:200`), and its test checks that string (`:309`);
  - **`readers_progress_while_command_input_remains_open_and_idle` gives no command input:** `sed -n 327,357p … | grep -c -E 'run\(|Input::Line'` prints 0;
  - **the binary is never run:** the directory has no `tests/` (`ls examples/e2e/live-identities` lists `BUILD.bazel`, `Cargo.toml`, `README.md`, `src`), and `sed -n 261,358p … | grep -c -E 'main\(|read_stdin'` prints 0;
  - **it never touches `fava`:** `git grep -n -E "\bfava::|use fava::|fava\.workspace" -- examples/e2e/live-identities` exits 1. The account app goes through `View`.
- **Claims that do not carry over, and why:**
  - **"never … performs network I/O"** describes that app, not the account vertical, whose `/profile` and `/relay-list` talk to named relays. `accounts.txt` and `watch.txt` name no relay, which is not a network check.
  - **"Blocking stdin runs on a dedicated thread, so it cannot stall either observer":** watches are read by commands, not by background tasks. The dedicated input thread is kept (decision 7); no script can observe it.
  - **"a snapshot may repeat a revision already read"** allows something; it promises nothing to prove.
  - **"Two independently attached `Live<AccountsSnapshot>` readers await `changed()` … without a command-to-render barrier", and "Each reader reports closure only when `changed()` returns `Closed`"** (`README.md`; `src/main.rs:74-92`). A line-at-a-time script cannot show a waiter parked in `changed()`, because a watch whose change has not been read returns at once. fava-live's own tests prove both:
    - `captured_levels_pair_each_value_with_its_exact_revision` (`crates/fava-live/src/lib.rs:824-847`) waits in `changed()` across 10 000 commits from another thread and a close, and reads a closed final level;
    - the test at `:1139-1158` keeps a `changed()` pending while closure is in progress, then gets `Err(Closed)` once it completes.
- **The other eight stay as they are:** fixture tests of specific contracts, in `//:all`. Each moves into its vertical's REPL when that vertical exists, one app per change, and is deleted in that change only once the REPL's scripts exercise every public API its README lists.
- **Next candidate: `publish-as-account`**, into the account app. Not here: the first command set does not cover temporarily unavailable signers (`examples/e2e/publish-as-account/main.rs:44-60`, whose shape `signer-encryption` decides), signed events by authors absent from Accounts, or relay AUTH.

### 12. The signer fact `/account list` shows is Pablo's open call

- **Open.** The pad's item "Should 'can this account sign right now?' go away?" offers two shapes, folded into `signer-encryption` either way:
  - **A:** `Account::has_signer() -> bool`; `SignerAvailability`, `Account::can_sign` and `Account::signer_availability` are deleted, and signing an account with no signer refuses as `NoSigner`;
  - **B:** `account.can(Operation::Sign)`, a `Live<bool>` the signer updates, and `sign` refuses when it is false.
- **Today's field goes either way.** Today's `Account::signer_availability` (`crates/fava-accounts/src/lib.rs:78-80`) and `can_sign` (`:83-85`) are what `signer-encryption` rewrites.
- **So `/account list` names its field after the method it reads:**
  - under A, each account is `{ public_key, has_signer }`, from `Account::has_signer()`;
  - under B, each account is `{ public_key, can_sign }`, from `account.can(Operation::Sign)`'s snapshot.
- **The refusal** for signing as an account with no signer is `NoSigner` under A. Under B the pad names no refusal, so the spec names none; task 2.2 writes the name `signer-encryption` gives it.
- **Task 2.2** deletes the option not taken from this decision and the `account-app` spec before anything is built.

### 13. Two parts: the engine lands on today's HEAD

- **Why.** No REPL exists: `git grep -n "reedline\|clap" -- '*.toml' '*.rs'` exits 1. Every change the account app waits for is unlanded: `ls openspec/changes` lists `event-cache-stores`, `save-before-delivery`, `relay-subscription-sharing`, `event-ingest-matching` and `scoped-operations` as open, and lists neither `signer-encryption` nor `one-door-per-account-transition`. Holding the engine behind them leaves people and agents with no REPL for days.
- **Part 1** (group 1 of the tasks) is gated on nothing unlanded. **Part 2** (groups 2 to 5) keeps the order in the proposal.
- **What each piece needs from fava2 today:**

  | Piece | fava2 on HEAD |
  | --- | --- |
  | `line`, `output`, modes, prompting, `/expect`, `/expect-failure`, `/help`, the deadline | none |
  | `/key generate` | none: `nostr::Keys` |
  | the owned `Fava` | `Fava::new(accounts, events, publications)` (`crates/fava/src/lib.rs:43-54`) over the memory stores, as `examples/e2e/reactive-feed/main.rs:91-99` builds it |
  | `/shutdown`, end of input | `Fava::shutdown(&self)` (`crates/fava/src/lib.rs:204`), which shuts `Accounts` down (`:209`) |
  | `/account add-signer`, `add`, `select` | `Fava::accounts()` (`:110`), `Accounts::{add_signer, add_account, select_account}` (`crates/fava-accounts/src/lib.rs:479`, `:460`, `:549`) |
  | `/account list`, `watch`, `changed` | `Accounts::live` (`:455`), `Live::{level, changed}` (`crates/fava-live/src/lib.rs:557`, `:577`), `Level::{value, revision, is_closed}` (`:363-373`) |
  | `Session::view` | `View`, which `scoped-operations` adds: part 2 |

- **How the engine holds `Fava` with no stand-in type.**
  - The engine owns the `Fava` it builds (decision 7), as a private field of `Session`. Part 1's commands all live in `e2e-repl`, so none needs a public accessor, and none exists.
  - `Session::view() -> &View` becomes public in part 2, when `View` exists, with `/profile` as its first caller outside the crate. No accessor is renamed, and no type stands in for `View`.
  - A change that reshapes `Fava::new` or `Accounts` before part 2 migrates the engine's one assembly and its `/account` calls like any example caller. Its `--workspace` gate fails otherwise (for example `scoped-operations/tasks.md:75`).
- **Public surface.** Part 1: `run`, `Commands`, `Session`, `Output`, `Secret`, `CommandError`, `KeyCommand` and `AccountCommand`, with no `args` module. Part 2 only adds: `View`, `Session::view`, `PublishArgs` and `ReadArgs`, whose first outside callers are `/profile` and `/relay-list`; nothing from part 1 is renamed or replaced. `Session::{add_watch, watch, remove_watch}` stay crate-private: their only callers are `/account watch` and `/account changed`, in the same crate, in both parts.
- **The first vertical is the account app's first cut:** `examples/e2e/account`, binary `account`, with `/key generate` and `/account add-signer|add|select|list|watch|changed`. It exercises every engine piece: binding and secrets (`add-signer`), a required argument prompted or failed (`select`), a fava2 error named (`UnknownAccount`), account watches kept by number (`watch`, `changed`), and `/shutdown` with closure read after it.
  - **Not an engine self-test app.** Its only callers would be tests, and tests never justify public API.
  - **Not `/key` alone.** `/key generate` takes no required argument, uses no fava2 surface and holds nothing, so prompting, account watches and `/shutdown` would have no caller.
  - **Not a relay vertical.** The relay state an app would read is being reshaped: `relay-state-without-demand` removes `Relay::connected()` and `Relay::nip11()` (`proposal.md:21`).
  - **The account calls are already the final door.** `Accounts` stays the one door to transitions (decision 10.3), under the same method names, and by decision 10.5 `add_signer` and `add_account` keep returning `Result`.
- **What waits for part 2, and why:**
  - `log-in` needs `Accounts::log_in` as one commit;
  - `sign` needs `View::sign` with `Scope::account`;
  - the signer field of `list` is decision 12;
  - the `Closed` refusal after `/shutdown` is decision 10.5;
  - `/profile`, `/relay-list`, `PublishArgs` and `ReadArgs` need `View::scoped`;
  - `clear-current` and `remove` need nothing unlanded, but every scenario that proves them logs in or signs, so they arrive with those.
- **Two account apps for a while.** `live-identities` stays until task 3.4, because part 1 cannot prove its signing claim. Part 1 claims none of its claims.

## Risks / Trade-offs

- **[In part 1, a transition after `/shutdown` panics and poisons the accounts lock (decision 10.5)]** → Part 1's scripts ask for none after `/shutdown`. A person who does sees the panic, which is the fava2 finding that part 2's gate (task 2.1) requires fixed.

- **[clap's value-validation errors quote the rejected text, which would print a mistyped secret]** → The `Secret` value parser's error carries no input, and the engine renders errors for `Secret` arguments from the argument name alone. Tested by the rejected-secret scenario.
- **[Computing missing arguments by hand could disagree with clap]** → It runs only after clap has already reported `MissingRequiredArgument`, and no command declares argument groups or conditional requirements. A unit test covers a positional and an option.
- **[A 30 s deadline is too short on a loaded CI host]** → The ordinary fixture answers on loopback in milliseconds. Nextest's 360 s and the supervisor's 300 s stay the outer bounds.
- **[A cache-off read in the process that published might not see the relay's copy of an event it already accepted]** → That would be an `event-ingest-matching` or `scoped-operations` defect: a cache-off subscription must show what its relays return. The scenario "The relay holds the profile" fails loudly and becomes a fava2 finding, not a REPL change.
- **[reedline 0.51.0 needs one networked fetch]** → Recorded in task 1.2, as for `rusqlite` and `imbl`. Every later gate runs offline.
- **[`/profile set` replaces the whole profile]** → Stated in the spec. Merging needs a read first and belongs to a later command.
- **[`one-door-per-account-transition` lands without the `Closed` refusal]** → Task 2.1 stops part 2's build. Otherwise the scenario "Shutdown closes every watch once" would panic the app mid-script (decision 10.5).
- **[`/account changed` with no pending change waits out the deadline]** → Scripts call it only after a transition they made. A person who calls it early gets the deadline error and the next prompt.
- **[Revision literals in `watch.txt` depend on a fresh process]** → Each script runs in its own process, starting at revision 0 (Context). A transition added to the script changes the literals after it, and the script fails loudly.
