# Resolution review: e2e-apps

Reviewer read `docs/specs/e2e-apps.md`, `misc.md`, `product.md`, `fava.md`, `accounts.md` (all
`git show master:`), `AGENTS.md`, both loose-ends pads, and searched `fava2-person.jsonl` +
`predecessors-person.jsonl` (all sessions, not only the area file) for: repl, e2e, example app,
colou?r/polished/screenshot, readme, profile/kind 0/metadata, tokio/runtime, count/accept/apply,
currentpubkey/current account/switch, scenario, poll, wait_for/settle, fail loudly, silent. Master
is `40187b4`. Every master claim below carries the search run this turn.

### e2e-apps A2: only `account` takes input; the other seven run fixed scenarios

Today: `git grep -n -E 'e2e_repl::run' master -- examples/e2e` hits only
`examples/e2e/account/src/main.rs:106`. `git grep -n -E 'stdin\(\)|read_line|Reedline'` over the
other seven app directories hits only fixture sockets (`publication-progress/src/main.rs:259`,
`simple-groups/main.rs:91`), no user input; the same pattern hits `Reedline` in
`examples/crates/e2e-repl/src/input.rs:11` (the search can hit). The seven apps run asserted
scenarios once and exit.

His words:

> the idea is that e2e apps is a repl that allows the user to do real things with it

2026-08-27 20:24, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> The current e2e literally has no user input.

2026-08-27 20:24, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> … As well as similar 2h loop critiquing the DX from an e2e app building experience (ie read the e2e agent notes and directives I mentioned in codex/pi/claude conversations in fava and fava2 about the idea of using REAL e2e apps with a REPL interface that allows for automation so agents and users can test real e2e across different verticals.

2026-09-12 09:02, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED.

Work: code + delete. Each fixed-scenario app becomes (or folds into) its vertical's REPL on
`examples/crates/e2e-repl`, its scenarios become checked-in scripts, and the old binary is deleted
in the same change (spec A19 already says this). Grouping is the agent's call (AGENTS.md: "Decide
implementation, order of work, and deletions"). Recommended grouping, one change each:
`publish-as-account` folds into `account` (his account scope names "publishing publishes with
the right account"); `reactive-feed` + `replaceable-update` into an events/subscriptions REPL;
`publication-progress` into a publications REPL; `relay-auth` into an authentication REPL;
`simple-groups` into a simple-groups REPL; `relay-query-routing-explorer` into a relays/routing
REPL. Fault fixtures (silent relay, failing `PublicationStore` wrapper, auth-matrix relays) stay
fixture-side; the scripts drive them through the same launcher. Size L (six changes, each M).
Risk: medium (fixture scenarios with exact wire audits must survive as scripts). Depends on the
library fixes below (polling, waits) or the new REPLs inherit the same workarounds. Plain changes
are enough; no OpenSpec needed.

### e2e-apps A14: a polished REPL with colours

Today: `git grep -n -E 'nu_ansi_term|Color::|Style::|Highlighter|Completer' master --
examples/crates/e2e-repl` is empty; `git grep -n -E 'DefaultPrompt::new'` hits
`examples/crates/e2e-repl/src/input.rs:58` (the only prompt: reedline's default, fixed label).
Results print as plain JSON (`src/output.rs`), errors as the error's `Debug` text
(`output.rs:151`). No completion, no contextual prompt, no colour.

His words:

> Does the repl have a nice ui with colors and shit like that? We want it to have a nice experience and be a polished repl. Show me screenshots of how a user would interact/see it

2026-08-28 21:48, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> Those would look pretty sick. Yeah let’s do it.

2026-08-28 21:52, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The agent's message before it listed what was missing: "no colors, completion, editing, contextual prompt, or structured layout", and sent an interaction concept and a completion concept.

Verdict: SETTLED.

Work: code, `examples/crates/e2e-repl/src/{input,output,run}.rs`. In a terminal only: coloured
results and errors, tab completion from the clap command tree, a prompt that shows the current
account, pretty-printed results. Script mode (non-terminal input) stays plain one-line JSON so
scripts and tests do not change. Size M. Risk low. Independent of everything else. Plain change.

### e2e-apps: public API owed an app

Today: `git grep -n -E '\.(count|query|watch|accept|apply|log_out|replace_signer)\(' master --
examples/` finds `FavaHandle::query` (`e2e-repl/src/args.rs:128`), `Events::watch`
(`publish-as-account/main.rs:119`, `event-samples`), the REPL's own `Session::watch`, and
iterator `.count()`s; no call of `Fava::{apply, accept, query, count, watch, log_out,
replace_signer}` or `FavaHandle::{count, watch}`. `git grep -n -E 'replace-signer|replace_signer'
master -- examples` hits only prose in `examples/e2e/README.md:35`, so `Accounts::replace_signer`
has no app either (`crates/fava-accounts/src/lib.rs:503`).

His words:

> Don’t drop count() these are public APIs, just because it has no app using it is a reason to include it in the right e2e app, not to delete it

2026-09-12 10:22, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

> Yes

2026-08-30 11:52, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. Answering a plan that began "keep only account create/import/list/switch/replace/remove"; "replace" is `replace_signer`.

Verdict: SETTLED.

Work: code. Where each goes (agent's call): `/account replace-signer` in the account REPL
(`Accounts::replace_signer`); a shared `/event` command set in the engine: `publish` (default or
scoped), `read` (`Fava::query` with no scope flags, `FavaHandle::query` with them), `count`
(`Fava::count`/`FavaHandle::count`), `watch` (`Fava::watch`/`FavaHandle::watch`, no relay work),
`accept` (`Fava::accept` of an event `/account sign` returned); `/scope apply` (`Fava::apply`) in
the events REPL. `Fava::{log_out, replace_signer}` get no app: they are passthroughs that go (next
item). Size M. Risk low. `publish-as-account`'s `stored_events` (item below) becomes the first
`count` caller. Plain change.

### e2e-apps / fava A7: `Fava`'s account passthroughs (the "second door")

Today: `crates/fava/src/lib.rs:191-231`: `accounts()` plus twelve one-line forwards to Accounts
(`log_in`, `switch_account`, `log_out`, `current_account`, `account_state`, `add_account`,
`add_signer`, `replace_signer`, `remove_account`, `select_account`, `clear_current_account`,
`can_sign_as`). `log_out` is `remove_account` and `switch_account` is `select_account` under a
second name. Callers: `git grep -l -E '\.(log_in|switch_account|log_out|account_state|clear_current_account)\('
master -- crates examples` hits `publish-as-account`, `reactive-feed`, `relay-auth`,
`replaceable-update`, `crates/fava-accounts/tests/accounts.rs` and `crates/fava/src/lib.rs`;
the REPL already goes through `fava.accounts()` (`e2e-repl/src/account.rs:91`).

His words:

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way, not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent had named only `/account log-in` (via `Fava::log_in`) as the second door.

> 1. there should (almost) never be two ways of doing the same thing -- for example in fava we had routing engines having a different way of querying relays that was different to how apps queried relays. That's an immediate tell of a bad design.

2026-09-03 08:06, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> YOU JUST FUCKING LOVE ADDING DOORS TO DO THINGS IN A MILLION DIFFERENT WAYS DONT YOU MOTHERFUCKER?!?!??!?!?!

2026-09-14 18:31, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`.

Verdict: RULE-DECIDED (one way to do a thing). His Sep 24 words remove `log_in`; the same rule
removes the other eleven, which are the same calls under the same or second names.

Work: delete. Remove the twelve forwards; callers use `fava.accounts()`. `Fava::sign`/`publish`
stay (they apply the scope, not a forward). Files: `crates/fava/src/lib.rs`, four apps, docs
(`fava.md` A6/A7, `accounts.md`). Size S. Risk low. Owned by the fava area (resolve-fava);
listed here because it removes two items from the owed-app list. Plain change.

### e2e-apps A21: a query that follows the current account across a switch

Today: `git grep -n -E 'Request::new\(|\.authors\(' master -- examples/e2e/account
examples/crates/e2e-repl` hits only `e2e-repl/src/args.rs:136` (a fixed filter). The live
current-account set feeding a request exists only in `reactive-feed`
(`examples/e2e/reactive-feed/main.rs:535`); `Request::authors(Live<BTreeSet<PublicKey>>)` exists
(`crates/fava-subscriptions/src/lib.rs:81`).

His words:

> That’s way too big of a surface for a single e2e app. It should just be account and stuff immediately related to it like publishing publishes with the right account, queries get automatically recompiled when the account switches if it’s using a $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

Verdict: SETTLED.

Work: code. A command that opens a subscription whose authors are the live current account, kept
across lines by number like `/account watch` (generalise the session's watches from accounts to
subscriptions, spec A17), plus a script: select alice, publish as alice and bob, watch shows
alice's; select bob, the same watch shows bob's and none of alice's. Files: `e2e-repl`
(`run.rs` session watches, `args.rs`), `examples/e2e/account/scripts/`. Size M. Risk low.
Pairs with the `/profile` replacement (next). Plain change.

### e2e-apps A21: `/profile set|show` kept against the agreed plan

Today: `examples/e2e/account/src/main.rs:21` (`Profile(Profile)`), `scripts/profile.txt`.

His words:

> Yes

2026-08-30 11:52, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`. The plan he answered said "remove profile, contacts, relay lists, NIP-05/NIP-11, bookmarks, and HTTP-provider work entirely".

> Go ahead. Apply.

2026-08-30 13:04, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

Verdict: SETTLED.

Work: delete + code. Drop `/profile` and `scripts/profile.txt`. The job it was kept for
(publish as the selected account, read the relay's copy with the cache off) moves to the shared
kind-agnostic `/event publish <content> --kind <n> --relay <url>` and `/event read` (kind always
required, his 2026-08-28 13:01 rule). Size S. Risk low. Same change as the item above.

### e2e-apps A7: READMEs show an external developer how the app uses fava2

Today: `git grep -n -E '```rust' master -- examples/e2e` is empty; `git grep -n -E '```' master --
examples/e2e/reactive-feed/README.md` hits only a `console` block (lines 11, 13). The READMEs
describe fixture contracts (`reactive-feed/README.md` last paragraph, `relay-auth/README.md`
endpoint list); `account/README.md` is a command list.

His words:

> The README we create for the e2e app should serve as a way of showcasing or explaining, to an external consumer how the e2e does things, for example, maybe at some point we have a article feed, so the readme of the e2e app could showcase how we it uses fava to create a complex feed in a very simple DSL and make it very appealing and approachable.

2026-08-27 20:50, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

Verdict: SETTLED.

Work: doc. Each REPL's README: what a person can do (a short session transcript), then the Rust
that does it (real snippets from the app). Fixture contracts move to
`examples/crates/e2e-support/live/README.md`. Do it for `account` now and for each app as it
becomes a REPL (A2), not twice. Size M overall. Risk none.

### e2e-apps: `examples/e2e/README.md` says "nine apps" and keeps "historical request notes"

Today: `examples/e2e/README.md:3` "all nine apps below"; the table lists eight
(`git ls-tree --name-only master examples/e2e/` shows eight directories + README). Lines 22-end
("historical request notes", "superseded shapes") restate the user's past words with transcript
numbers such as "(33882, 39470)"; the ledger (`docs/EXPLICIT_REQUIREMENTS.md`) and the specs now
hold his words.

His words:

> do you not understand that "just in case" is pollution? if there's no good reason to keep something then dont keep it, if there's good reason to keep it then it should be fixed and worked until its merged....

2026-08-26 12:46, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`.

Verdict: RULE-DECIDED (keep nothing just in case; one home for his words, AGENTS.md "The ledger
holds only the user's words").

Work: doc. Drop the count ("the apps below"), delete the historical section. File
`examples/e2e/README.md`. Size S. Risk none. Plain change.

### e2e-apps: `fava-publications` silently does nothing without a Tokio runtime

Today: `git grep -n -E 'try_current' master -- crates` hits only
`crates/fava-publications/src/lib.rs:1640,1795,1900,1937`, each `let Ok(runtime) =
Handle::try_current() else { return; }`. `start_progress_observer` (`:1899`) runs from
`Publications::new` (`:1012`), so a `Publications` built off-runtime never starts its observer
and accepts publishes that never progress. `fava-relay` spawns through a `TaskTracker`
(`crates/fava-relay/src/relay.rs:766`), which panics off-runtime: the two owners disagree.

His words:

> Yes. Should we have some way of making simple groups fail loudly when something attempts to use it but the fava builder hasn’t called that with_thing? Such that if an app forgets that part it becomes obvious that things won’t work?

2026-08-29 23:22, Claude Code session `d65dca15-449d-4cab-9ad6-91d637f1120a`.

> for item 02, any mix of exclusive relays and demand for routing should simply faily at the scoped() call level -- any invalid combination should immediately fail:

2026-09-17 15:25, Pi session `01a0af10-907f-765a-af35-b12fc1d4da15`.

Verdict: RULE-DECIDED (a setup mistake fails at once, where it is made; no silent no-op).

Work: simplify. `Publications::new` takes `Handle::current()` once (fails at construction off a
runtime, as `fava-relay` already does) and keeps it; the four `try_current` escapes are deleted.
File `crates/fava-publications/src/lib.rs`; spec line in `e2e-apps.md` Design ("logged by the
build as a follow-up") goes. Size S. Risk low (every test already runs in a runtime; any that
does not will now fail and show it). Owned by publications. Plain change.

### e2e-apps A8: two apps poll relay connection state

Today: `git grep -n -E 'from_millis\(25\)|sleep\(|interval\(' master -- examples/e2e` hits
`simple-groups/main.rs:314` (`while connected(..) != wanted { sleep(25ms) }`) and
`reactive-feed/main.rs:415` ("connections are polled"). Cause (`simple-groups/main.rs:300-304`):
reading `fava.relays().relay(url).connected()` creates a relay handle, and a held handle keeps
the relay connected, so the app cannot hold one to wait on. Spec A8 says "no polling".

His words:

> strict "nothing should poll", if something polls or would be better if it polls, 99% of the time there's a better design to be had

2026-09-03 08:03, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> if something sucks on fava stop -- nip29-test is just a DX tester of fava -- you shouldn't try to benf nip29-test to work around fava suckiness -- we want to fix fava

2026-08-26 14:17, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`.

Verdict: RULE-DECIDED.

Work: code in `fava-relay` (the pad's `relay-state-without-demand`): the pool exposes a relay's
live connection state without creating demand; then delete both polls. Size M. Risk low. Owned by
relays. Must land before `simple-groups`/`reactive-feed` become REPLs. Plain change.

### e2e-apps: 17 hand-rolled `wait_*` helpers (pad: live-wait-for)

Today: `git grep -n -E 'fn wait_[a-z_]+' master -- examples/e2e examples/crates/e2e-repl` counts
17 (e.g. `publish-as-account/main.rs:123`, `replaceable-update/src/main.rs:63`,
`simple-groups/main.rs:184,221,237,306,329,384,422`); the REPL repeats the pattern inline
(`e2e-repl/src/args.rs` loops on `changed()` until terminal / until every relay sent EOSE).

His words:

> so when building e2e apps we must not only check that things work as we expect, but also that the e2e app doesn't need to do any unnecessary ceremony, bend over backwards to accommodate some unconfortable design, or that we ask the app to do things that fava should provide its users.

2026-08-27 20:50, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

Verdict: RULE-DECIDED (fix fava, not the app). The shape is an implementation call with an Opus
review, not a question for him.

Work: code in `fava-live`: one composite "wait until this live value satisfies a predicate"
over the existing `changed()` primitive; apps and the REPL delete their loops. Size M. Risk low.
Owned by live-values. Before the A2 conversions. Plain change.

### e2e-apps: `account_result` shim because `AccountError` is not an error

Today: `git grep -n -E 'impl (fmt::)?Display for AccountError|impl (std::error::)?Error for
AccountError' master -- crates/fava-accounts` is empty; `git grep -n -E 'impl fmt::Display for'`
on the same file hits `SignerError` (`:56`) and `SignError` (`:161`). `fn account_result` shims
exist in `publish-as-account/main.rs:90`, `reactive-feed/main.rs:223`, `relay-auth/src/main.rs:118`.
(The pad's fourth, `live-identities`, is deleted: `git grep -n live-identities master` hits only
the archived change.)

His words:

> if something sucks on fava stop -- nip29-test is just a DX tester of fava -- you shouldn't try to benf nip29-test to work around fava suckiness -- we want to fix fava

2026-08-26 14:17, Pi session `01a03e6d-f182-7436-9fcc-9c7551c8674b`.

Verdict: RULE-DECIDED.

Work: code + delete. `impl Display + Error for AccountError`; delete the three shims. Size S.
Risk none. Owned by accounts. Plain change.

### e2e-apps: `publish-as-account` reads the store through `Events` beside `Fava`

Today: `examples/e2e/publish-as-account/main.rs:118-121` `stored_events` calls
`events.watch(vec![Filter::new()])` and counts the opening; the app keeps an `Events` handle next
to its `Fava` (`:101-115`) for this.

His words: none on this call; see the one-door quotes above (2026-09-03 08:06).

Verdict: RULE-DECIDED (one way to query; apps use `Fava`).

Work: simplify. `fava.count(&[Filter::new()])`; drop the returned `Events`. Size S. Folds into
the owed-app work (first `Fava::count` caller) or into `publish-as-account`'s move into the
account REPL.

### e2e-apps A4: Croissant not used

Today: fixtures are `nostr-rs-relay` (`BUILD.bazel:29`, `MODULE.bazel:47`) and Verse
`groups_relay`; `git grep -n -i croissant` over the same files is empty.

His words:

> start a croissant relay (/Users/pablofernandez/Work/croissant) and use it for this

2026-08-24 08:27, Claude Code session `00cd6715-1178-49ba-b832-935778b5f1c0`. An instruction for one live run in the predecessor; the demand behind it (a real local relay, no opt-in) is met.

Verdict: NOT-A-THING.

Work: none.

### e2e-apps A11, A12, A15: grammar, script mode, `dump`

Today: `$name = /command` binding, no-pty script mode that fails at the first bad line,
`/expect` and `/expect-failure` (`e2e-repl/src/line.rs`, `run.rs`). No `dump`.

His words:

> cant the harness simply be, when the e2e repl runs it allows receiving a list of commands and it just runs through them? no pty attached so if one of the commands would require an input it would just fail and hence the script is known to be broken?

2026-08-27 20:57, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

His 2026-08-27 20:24 sketch (with `dump`) said "That could take any way you want" and "all these
commands are completly made up".

Verdict: NOT-A-THING.

Work: none.

### e2e-apps A18, A22, A23: `/account log-in`, required `--kind`, secrets, `/relay-list`, misquote

Today: no `log-in` subcommand (`e2e-repl/src/account.rs:43-86`); `kind: u16` required
(`account.rs:83`; `git grep -n -E 'kind: Option<u16>|default_value'` on it is empty); `/key
generate` prints `secret_key` in full (`account.rs:34`, test `account/tests/scenarios.rs:66`);
`git grep -n -E 'relay-list|RelayList' master -- examples/e2e/account examples/crates/e2e-repl`
is empty; the pad's misquote "no separate scenario format … prose assertions": `git grep -n -E
'no separate scenario format|prose assertions' master` is empty while `git grep -n -E 'shared
REPL engine' master -- examples/e2e/README.md` hits `:24`.

His words:

> `group post <content> [--kind <kind>] => kind can't be optional -- otherwise we're giving preference to some content kind on nip29 groups when no content kind should be treated special

2026-08-28 13:01, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

> This is TESTING surface! Even if any of that garbage reasoning made sense, which they absolutely fucking don’t, ALL of these data will be testing including the fucking private keys!!!

2026-08-29 06:05, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

Verdict: NOT-A-THING (today's `e2e-account-repl` landing, 8c107ae, applied them; the pad's
questions 15, 16, 17 and the "/relay-list" half of 14 are stale).

Work: pad cleanup only.

## Simplify / cohesion

- `Fava`'s twelve account forwards (`crates/fava/src/lib.rs:191-231`): second door to
  `Accounts`; one-way rule. Covered above.
- `examples/e2e/README.md:22-end`: a second copy of his past words, with transcript numbers
  nobody can resolve; ledger is the one home. Covered above.
- `fava-publications` `try_current` escapes (4 sites): silent no-op where `fava-relay` panics;
  two behaviours for one mistake. Covered above.
- `account_result` shims (3 apps): app bending around a library gap. Covered above.
- `publish-as-account` holds `Events` beside `Fava` to count: second query door in an app.
- Current account as a live set is hand-written in every caller:
  `fava.accounts().live().map(|a| a.current().into_iter().collect())` in
  `reactive-feed/main.rs:535`, `crates/fava-follows/README.md:10`,
  `crates/fava-simple-groups/README.md:15`. His 2026-09-15 09:52 sketch writes it as
  `fava.session().currentPubkey()`. Ceremony the e2e rule says fava owns; candidate for a
  one-line `Accounts` live accessor, owned by accounts. The account REPL's `/profile show`
  fallback `subject()` (`account/src/main.rs`) reads the snapshot the same way.
- `CommandError::from_error` prints `Debug` (`e2e-repl/src/output.rs:151`); once
  `AccountError` and the others have `Display`, the REPL prints the error's text, and colour work
  styles it.
- Layout drift: three apps keep `main.rs` at the package root (`publish-as-account`,
  `reactive-feed`, `simple-groups`), the rest use `src/main.rs`. Disappears with the A2
  conversions; do not fix separately.
- 17 `wait_*` helpers + two polls: library gaps (live-values, relays), covered above.

## Summary

Counts: SETTLED 6 (A2 REPLs, polished REPL, owed APIs, account-switch query, drop `/profile`,
README showcase); RULE-DECIDED 7 (passthroughs, README count + history, runtime, polling, waits,
`AccountError`, `Events` in publish-as-account); OPEN 0; NOT-A-THING 3 (Croissant; grammar,
script mode, `dump`; log-in, kind, secrets, relay-list, misquote).

Order (smallest first, dependencies respected):
1. `examples/e2e/README.md`: count + delete history (S, doc).
2. `AccountError` `Display`/`Error`, delete the three shims (S).
3. `Publications::new` takes the runtime once; delete the four escapes (S).
4. Delete `Fava`'s account forwards; callers use `fava.accounts()` (S).
5. Account REPL: shared `/event publish|read|count|watch|accept`, `/account replace-signer`,
   drop `/profile`, add the current-account-following watch and its script, README showcase (M).
6. Polished REPL: colour, completion, contextual prompt, terminal only (M).
7. Library: relay connection state without demand; live wait helper (M each).
8. Convert the six remaining app groups to vertical REPLs, one change each, README showcase each,
   `/scope apply` and the rest of the owed APIs in the events REPL (L).
