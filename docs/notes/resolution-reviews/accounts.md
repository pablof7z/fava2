# Resolution review: accounts

Master is `40187b4`. Every master fact below was read this turn with `git show master:<path>` or
`git -C /Users/pablofernandez/Work/fava2 grep -n -E '<pat>' master -- <paths>`.

### accounts A18 / pad 11 "one-door-per-account-transition": `Fava`'s account passthroughs

Today: `Fava::accounts()` returns the owner (`crates/fava/src/lib.rs:191`). Beside it, `Fava`
forwards twelve account methods under two vocabularies: `log_in` (`add_signer` then
`select_account`, :194), `switch_account` (:199), `log_out` (:202), `current_account` (:205),
`account_state` (:208), `add_account` (:211), `add_signer` (:214), `replace_signer` (:217),
`remove_account` (:220), `select_account` (:223), `clear_current_account` (:226), `can_sign_as`
(:229). Callers of the passthroughs (`git grep -n -E '\.(log_in|log_out|switch_account|account_state|clear_current_account|replace_signer|can_sign_as)\(' master`):
`examples/e2e/publish-as-account/main.rs:239-357`, `examples/e2e/replaceable-update/src/main.rs:159,253`,
`examples/e2e/reactive-feed/main.rs:642`, `examples/e2e/relay-auth/src/main.rs:343,350,373`.
`experiments/reactive-grammar` has its own `switch_account` (`experiments/reactive-grammar/src/lib.rs:610`),
not `Fava`'s. The account REPL already goes through `session.fava().accounts()`
(`examples/crates/e2e-repl/src/account.rs:93`).

His words:

> remove the seocnd door, fine ,and yes, start building that e2e-account-repl thing; all the way, not just part 1

2026-09-24 19:55, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`. The agent's message
just before named `Fava::log_in` as "a second door" and said the REPL "doesn't wait on deleting the
account passthroughs on `Fava`".

> 1. there should (almost) never be two ways of doing the same thing -- for example in fava we had routing engines having a different way of querying relays that was different to how apps queried relays. That's an immediate tell of a bad design.

2026-09-03 08:06, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> ok, for now I want .scoped() to be the only way of doing this kind of thing. no only, via, account, etc.... we might add the syntax sugar later …

2026-09-17 07:59, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`. It is about scope
shorthands, but it states the same preference: the owner's door first, sugar only later.

Verdict: SETTLED for `log_in`; RULE-DECIDED for the other eleven. Each one is a second door to an
`Accounts` method `fava.accounts()` already exposes. Two of them are the same call under a second
name (`switch_account` = `select_account`, `log_out` = `remove_account`). His own pseudocode goes
through a sub-owner (`fava.session.current_account()`, 2026-09-06; `fava.sessions.login(...)`,
2026-09-07), which is `fava.accounts()` today. Nothing he said asks for a single combined "log in"
transition. `add_signer` then `select_account` does that job, and his 2026-08-13 sketch
`engine.sessions.add(signer, active = true)` is illustrative by his own words ("don't follow the
`engine.sessions.add` too blindly").

Work: delete. Remove the twelve passthroughs from `crates/fava/src/lib.rs:194-231`. Keep
`Fava::accounts()` and `Fava::sign`: `sign` goes through the scoped handle like `publish`. Repoint
the four e2e apps listed above and any `crates/fava` tests to `fava.accounts().…`. Update
`docs/specs/fava.md` A6/A7 and `docs/specs/accounts.md` A18. Size S. Risk low: the change is
mechanical and compile-checked. Nothing depends on it. Merge it with the `AccountError` item below,
since both touch the same app shims. A plain change is enough; no OpenSpec needed.

### accounts pad 11b: `AccountError` is not an `Error`

Today: `AccountError` (`crates/fava-accounts/src/lib.rs:142`) has only `Debug`. `git grep -n -E
'impl.*(Display|Error) for AccountError' master` is empty, while `SignerError` (:56, :62) and
`SignError` (:161, :179) implement both. Three apps carry an `account_result` shim that turns it
into an `io::Error` with `{error:?}`: `examples/e2e/publish-as-account/main.rs:90`,
`examples/e2e/reactive-feed/main.rs:223`, `examples/e2e/relay-auth/src/main.rs:118`. That is three,
not the pad's four: `live-identities` no longer has one (`git grep -n 'fn account_result' master`
hits only those three). The REPL gets around it with `CommandError::from_error(&impl Debug)`
(`examples/crates/e2e-repl/src/output.rs:151`).

His words:

> … e2e_rules_add({ title: "Never bend the E2E app to accommodate bad Fava DX", summary: "The whole point of E2E apps is to prove Fava can do things in a satisfying DX and that things just work. If the E2E app is doing unconfortable shit, then we should fix Fava, not fix the E2D app" …

2026-09-01 11:36, Pi session `01a05c2e-ccd7-7a8f-bc6e-abde8c661f3a`.

Verdict: RULE-DECIDED. The shims exist because the library error cannot be `?`-ed into
`Box<dyn Error>`. The rule is to fix Fava, not the app.

Work: code. Add `Display` and `std::error::Error` for `AccountError`, matching `SignError`. Delete
the three `account_result` shims and use `?`. Size S, risk none. Do it together with the
passthrough deletion (same files) and after the shutdown item, which adds a variant. A plain change
is enough.

### accounts A19 / pad 12: account changes panic after shutdown

Today: `Owner::shutdown` closes the accounts value (`crates/fava-accounts/src/lib.rs:922`). Every
transition goes through `mutate` → `commit`, which calls `value.replace(..)` and
`.expect("Accounts live value remains open while its owner exists")` (:889-895). `Value::replace`
returns `Err` once the producer is closed (`crates/fava-live/src/lib.rs:273-285`). So `add_account`,
`add_signer`, `replace_signer`, `remove_account`, `select_account`, `clear_current_account` and
`refresh_signer_availability` panic after `fava.shutdown()`, and the panic happens while the state
lock is held. The account app checks that its watches close after `/shutdown`
(`docs/specs/e2e-apps.md:596`), so no longer closing the value at shutdown is not an option. Also,
`add_account` and `add_signer` return `Result<_, AccountError>` but never return `Err` (:460-496).

His words:

> I never said anything about "shutdown" because I don't give a fuck about it …

2026-09-24 09:15, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`.

Verdict: RULE-DECIDED. He leaves shutdown behaviour to the agent, and a panic is a defect, not a
behaviour. The simplest coherent fix is to refuse, as `Events` does after shutdown: "`accept`
returns `Closed`" (`docs/specs/events.md:654`, A22).

Work: code. Add `AccountError::Closed`. In `mutate`, when the owner is shut down, return it before
changing any state, so the check runs under the lock and nothing is half-applied.
`clear_current_account` then returns `Result<(), AccountError>`. With this, the `Result`s on
`add_account` and `add_signer` get a real error. Update A12/A19 in `docs/specs/accounts.md`. Add a
REPL script line: `/expect-failure` on `/account add` after `/shutdown`. Size S. Risk low. Do this
before the `AccountError` `Error` impl so `Display` covers `Closed`. A plain change is enough.

### accounts A6 / "Requested, not met" #4: two signing calls, `sign` and `wait_and_sign`

Today: `Accounts::sign(builder, Option<PublicKey>)` signs at once and fails with
`SignerUnavailable` when the signer is down (`crates/fava-accounts/src/lib.rs:625-658`).
`Accounts::wait_and_sign(builder, author) -> SigningRequest` waits with no timeout (:664-711).
Callers: Publications uses `wait_and_sign` (`crates/fava-publications/src/lib.rs:1968`), and so
does relay authentication, which awaits the request with its own loop (`crates/fava/src/lib.rs:66-76`).
The app door `FavaHandle::sign` uses `sign` (`crates/fava/src/lib.rs:324-325`). Publications also
has its own `NoSigner` / `NoCurrentAccount` admission check before it calls `wait_and_sign`
(`crates/fava-publications/src/lib.rs:1340-1375`). So with Bob's signer offline,
`fava.scoped(bob).publish(b)` waits but `fava.scoped(bob).sign(b)` fails.

His words:

> as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing; …

2026-08-19 21:01, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> … the spec does gather that we want signing to go through one door instead of being something that each part has to figure out.

2026-08-19 20:50, Pi session `01a0198b-ac01-7fa8-97ba-e365c60af4b0`.

> 10. ok. The NIP46 support is WIP, but we want to architect considering that signatures are async and can take actual real time.

2026-08-12 11:37, Codex session `019ff067-4650-7720-9526-4a9bb2c3e9b7`.

> … internally something like let sig = fava.sign(event).async? -> state = awaiting_signature ---- if the signer is not there it just sits there and might never succeed and some retry catches it? I don't know …

2026-09-04 12:25, Codex session `01a06c15-d2ba-7101-8760-294407e415b6`. This one is hedged, but it
pictures `fava.sign` as asynchronous and waiting for an absent signer.

> "should publishing through a read-only session fail immediately" => yes, agreed. …

2026-09-07 10:22, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

Verdict: SETTLED. "One way of signing" is firm, and so is "signatures are async and can take actual
real time". Two calls that differ exactly on an unavailable signer are two ways. The writer's
reading, that the 2026-09-10 "update the spec" kept `sign`, rests on the agent's critique, not on
his words.

Work: simplify. Keep one operation in `Accounts`: resolve the author (the named account, else the
current one), refuse at once with `NoCurrentAccount` / `UnknownAccount` / a no-signer error (his
read-only rule), then return the waiting `SigningRequest`. Give the request one await (for example
`SigningRequest::result().await`). Relay authentication's hand loop (`crates/fava/src/lib.rs:66-76`)
and `FavaHandle::sign` both use it, and `FavaHandle::sign` becomes `async`. Publications drops its
own `NoSigner` / `NoCurrentAccount` admission copy and maps the `SignError`. Delete the immediate
`sign`. What apps see changes in one way: `fava.sign` for an account whose signer is attached but
unavailable now waits instead of failing. With `LocalSigner` it never waits. Callers:
`crates/fava/src/lib.rs:66,325,1056-1062`, `crates/fava/tests/scoped_api.rs:71`,
`crates/fava-publications/src/lib.rs:1340-1375,1968`, `examples/crates/e2e-repl/src/account.rs:153`,
`examples/e2e/publish-as-account/main.rs:321`, `crates/fava-accounts/README.md:31`. Size M. Risk
medium: the Publications admission path changes. The async `Signer` trait is not needed; it stays
parked (next item). Do this after the passthrough deletion. A plain change is enough, but it touches
accounts, publications and fava, so run the design review first.

### accounts parked signer work: A5, A16, A17, "Requested, not met" #1 and #2

Today: `Signer::sign` is blocking (`crates/fava-accounts/src/lib.rs:34`). The only signer is
`LocalSigner` (`crates/fava-signer-local`). `git grep -n -i -E 'nip44|nip04|nip46|RemoteSigner|encrypt' master -- crates`
is empty (pad "Parked" rows). Only `can_sign_as` exists as a capability check (:618).

His words:

> * signer encryption, nip46 support are not to be done yet …

2026-09-24 08:25, Claude Code session `79136afc-dd51-4119-a299-5ab0699429c6`.

> … I'd say that all signers can have parts that are unavailable; for example some signers can't do nip44 encryption/decryption so some kind of ".can_\<x>?" will need to be supported. …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

Verdict: SETTLED (parked). Per-capability checks (".can_<x>?"), NIP-04/NIP-44 encryption with
upgrade-on-save, the async `Signer` trait and NIP-46 all wait. Per-capability checks only mean
something once a capability other than signing exists.

Work: none now. Spec: in "Requested, not met", mark the two items as parked rather than unmet. When
unparked, capability checks join the snapshot's `Account` beside availability.

### accounts pad open decision "Can this account sign right now?" (`SignerAvailability`, `can_sign_as`)

Today: `SignerAvailability::{Available, Unavailable}` (`crates/fava-accounts/src/lib.rs:16`),
`Signer::availability` (:27), `Account::signer_availability()` / `can_sign()` in the snapshot
(:78, :83), `Accounts::can_sign_as` (:618), `refresh_signer_availability` (:574). Publications uses
the snapshot's availability for its admission (`crates/fava-publications/src/lib.rs:1347,1369`). The
REPL shows `can_sign` (`examples/crates/e2e-repl/src/account.rs:181`). The pad weighs A (delete it:
a signer that is not ready is a slow future, and the only refusal is `NoSigner`) against B (keep it).

His words:

> there can be different types of signers, each in their own crate, signers can take time to answer or they might be temporarily unavailable

2026-09-03 07:45, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> … the account is still known, it's part of the restored sessions, it's just the signer is currently "down" or whatever, …

2026-08-13 09:10, Codex session `019ffa34-cdfe-7171-a6c2-6ad978d61833`.

> the app also needs to fucking know if the event is failing to be signed (i.e. a remote signer is not reachable) so that's also something we need to know …

2026-08-17 15:38, Claude Code session `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`.

> unsigned publications need to be included (i.e. I should be able to publish something while offline and see it as an unsigned event because my signer is not available right now) …

2026-09-10 20:28, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED: keep it (B). "Temporarily unavailable" and "currently down" are states he named,
and he wants the app to be able to see them. Option A would drop exactly that fact. It is not a
question for him.

Work: none on the concept. The duplicate reads are covered under "Simplify / cohesion". Delete the
pad's open-decision entry.

### accounts A14: `Scope::account` is a public key, not "a signer or a session"

Today: `Scope::account` carries a `PublicKey`. `FavaHandle::sign` passes `self.scope.account()`,
an `Option<PublicKey>`, to Accounts (`crates/fava/src/lib.rs:325`).

His words:

> … Scope::account shouldn't be `Current`, I don't know what that `Current` class is but it's wrong, it should be a signer or a session

2026-09-17 08:07, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> let's focus on minimal changes, don't change anything just because I use the wrong name like "Signer" or "Account" -- stay focused on the minimal possible change we can ship related to this scoped() thing …

2026-09-17 08:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

> … 2. B. But .explicit shouldn't be an npub... npub (any bech32) is outward-facing decoration; internally it should be a pubkey. Nothing internal should use bech32 encoding, …

2026-07-28 20:16, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

Verdict: SETTLED. The 08:07 target was the `Current` marker, which is gone. At 08:36 he withdrew the
naming push. The key form matches his 07-28 rule.

Work: none. Delete the pad question "accounts A14".

### accounts A15: "account" or "session"

Today: everything says account: the crate `fava-accounts`, `Accounts`, `Account`, `AccountError`,
`Scope::account`, `current_account`.

His words:

> … 5. I don't like the term "account". Keys are NOT accounts, and that's a philosophical stance. …

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> … 5-6. Ok, converging too, mark it down. …

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> let's focus on minimal changes, don't change anything just because I use the wrong name like "Signer" or "Account" -- stay focused on the minimal possible change we can ship related to this scoped() thing …

2026-09-17 08:36, Codex session `01a0ae59-65f8-7c20-bc45-c99c9725893e`.

Verdict: OPEN. On 09-07 he rejected "account" as a stance and agreed to converge on "sessions". On
09-17 he stopped a rename, but only within "this scoped() thing". His words conflict, and naming a
core concept is his call.

Question: The thing fava knows you can act as (a public key, maybe with a signer attached) is
called an *account* everywhere today. On Sep 7 you said "Keys are NOT accounts" and leaned toward
*session*. Rename it now, or keep "account"?

```rust
// today
fava.accounts().add_signer(signer)?; fava.accounts().select_account(alice)?;
fava.scoped(Scope { account: Update::set(Some(bob)), .. })?.publish(b)?;
// renamed
fava.sessions().add_signer(signer)?; fava.sessions().select(alice)?;
fava.scoped(Scope { session: Update::set(Some(bob)), .. })?.publish(b)?;
```

Recommendation: keep "account" for now. The rename is mechanical, touches every crate and app, and
changes no behaviour. If you want "session", it lands as its own change after the
passthrough/signing cleanup, so it does not grow those.

### accounts `replace_signer` beside `add_signer` (A10)

Today: `add_signer` "attach or reattach" (`crates/fava-accounts/src/lib.rs:478-496`).
`replace_signer` does the same but refuses an unknown key (:503-521). `git grep -n
'\.replace_signer(' master` finds only tests (`crates/fava-accounts/tests/accounts.rs`,
`crates/fava/tests/shutdown_release.rs:283`, test modules in `fava-follows`, `fava-publications`,
`fava-publications-redb`), the README (`crates/fava-accounts/README.md:71`) and the `Fava`
passthrough (:217). No app calls it.

His words:

> … it's not, no removeSigner, just remove() …

2026-08-13 09:27, Codex session `019ffa34-cdfe-7171-a6c2-6ad978d61833`, rejecting a separate
variant of an existing transition.

Verdict: RULE-DECIDED: one door per thing, and no API kept for tests. Reattaching a signer to a
known account is `add_signer`.

Work: delete `Accounts::replace_signer`. Repoint the tests and README to `add_signer`. Update A10.
Size S, risk none. Do it with the passthrough deletion (`Fava::replace_signer` goes there anyway).

### accounts pad 21: the account app never follows the current account in a query

Today: the account REPL has no command that feeds the current account into a query. `git grep -n
-i -E 'subscribe|query|authors' master -- examples/e2e/account examples/crates/e2e-repl/src` hits
only `args.rs:128,136`, a fixed-filter `newest` read. The hit check: `Request::authors(Live<…>)`
exists, and `fava.accounts().live().map(|a| a.current()…)` appears in
`crates/fava-follows/README.md:10`.

His words:

> It should just be account and stuff immediately related to it like publishing publishes with the right account, queries get automatically recompiled when the account switches if it’s using a $currentPubkey reactive in the filter, stuff like that.

2026-08-30 11:46, Pi session `01a044cb-c1e4-7be3-86c3-2674ef5df3ea`.

Verdict: SETTLED.

Work: code in the e2e-apps area. Add a REPL command that subscribes with the current account as a
live author set, plus a script that switches accounts and expects the results to follow. Size M.
Risk low. Hand it to e2e-apps; nothing in accounts changes.

### accounts A20: all-zero placeholder signature

Today: Accounts never makes a placeholder (`git grep -n -E 'zero|placeholder' master --
crates/fava-accounts` is empty). The zeros live in Publications (`crates/fava-publications/README.md:5`,
`crates/fava-publications-redb/src/lib.rs:332`) and in the event model
(`crates/fava-event-model/src/lib.rs:313`).

His words:

> … the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field …

2026-09-15 11:43, Pi session `01a0a489-86fd-7592-9c25-e355658fb1c9`.

Verdict: NOT-A-THING for accounts. Publications owns this (its A4). My read for that reviewer: the
firm part (the value is an `Event`) is met, and zeros are the only "empty" a 64-byte `nostr`
`Signature` can hold.

Work: none here. Spec: drop A20 from accounts, or leave it as a pointer only.

## Simplify / cohesion

- **Twelve `Fava` account passthroughs.** Covered above (one door; "remove the seocnd door").
- **`replace_signer` duplicates `add_signer`.** Covered above (one door; used by no app).
- **Two signing calls.** Covered above ("one way of signing"). Relay authentication's hand-written
  await loop over `SigningRequest` (`crates/fava/src/lib.rs:66-76`) is the code that `FavaHandle::sign`
  would otherwise need a second copy of. A single `SigningRequest` await removes both.
- **Publications re-derives signing admission.** Resolving the author and refusing
  `NoSigner`/`NoCurrentAccount` happens in `crates/fava-publications/src/lib.rs:1340-1375`, outside
  the accounts owner. That is "something that each part has to figure out". It folds into the
  one-signing-door work.
- **Two revision counters for one value.** `AccountsSnapshot::revision()` / `AccountsRevision`
  (`crates/fava-accounts/src/lib.rs:98,127`) counts the same commits as the live `Level::revision()`
  (`crates/fava-live/src/lib.rs:368`). The REPL already shows the `Level` one
  (`examples/crates/e2e-repl/src/account.rs:170`), and `fava-routing` has the same pattern
  (`RouteRevision`, `crates/fava-routing/src/lib.rs:187`). This violates one door per thing. It
  spans owners, so hand it to the live-values review rather than fixing it in accounts alone.
- **Never-failing `Result`s.** `add_account` and `add_signer` cannot return `Err`
  (:460-496). The `Closed` fix above gives them a real error. Without that fix, they should return
  `()` / `PublicKey`.
- **Three availability readers.** `Accounts::can_sign_as(k)` is
  `snapshot().account(k).is_some_and(Account::can_sign)` (:618-622), and `Account::can_sign()`
  is `signer_availability() == Some(Available)` (:83). Callers of `can_sign_as` outside
  tests/README: only the `Fava` passthrough, and `examples/e2e/relay-auth/src/main.rs:343,350`
  through it. Low value; I'd delete `Accounts::can_sign_as` with the passthroughs (rule: one door;
  no API kept for tests), keeping the snapshot's `Account::can_sign()`, which live readers need.
- **Naming drift in docs.** `examples/e2e/README.md:36` still describes `fava.with_account(...)`,
  which `scoped` replaced (2026-09-17). This belongs to e2e-apps.

## Summary

Counts: SETTLED 6 (A6 one signing path; parked signer work; availability kept; A14; pad 21; the
`log_in` half of A18). RULE-DECIDED 4 (the other eleven passthroughs; `AccountError` as an `Error`;
the post-shutdown panic; `replace_signer`). OPEN 1 (A15 account vs session). NOT-A-THING 1 (A20 for
accounts).

Order, smallest first, following dependencies:
1. Post-shutdown panic: `AccountError::Closed`, `mutate` refuses (S).
2. `AccountError`: `Display` + `Error`; delete the three `account_result` shims (S).
3. Delete the twelve `Fava` passthroughs, `Accounts::replace_signer` and `Accounts::can_sign_as`;
   repoint the apps, tests and READMEs (S). Steps 1-3 can be one plain change.
4. One signing door: a single `Accounts` operation returning `SigningRequest` with one await;
   `FavaHandle::sign` async; Publications drops its admission copy; delete the immediate `sign`
   (M; run the design review first).
5. Hand to e2e-apps: the current-account-following query in the account REPL (M). Hand to
   live-values: the duplicate revision counters.
6. Spec and pad updates: accounts A6, A10, A12, A14, A16, A18, A19, A20; fava A6/A7; remove pad
   items 11, 12, the "Can this account sign" decision and the questions A14, A16, A18.
