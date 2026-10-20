# Resolution review: authentication

Reviewer's own reading of `docs/specs/authentication.md` at master 40187b4 against the whole corpus
(`fava2-person.jsonl`, `predecessors-person.jsonl`), the pad (`fava2/loose-ends` default.md,
questions-from-specs.md), `AGENTS.md`, `docs/specs/product.md` and the code. Every master claim
below was checked this turn with `git -C ~/Work/fava2 grep … master` or `git show master:…`.
No active OpenSpec change touches this area (`git ls-tree master openspec/changes/` lists only
`archive`).

### authentication "generation" (A9, name)

Today: `crates/fava-relay/src/relay.rs:99-101` `ConnState.generation: u64` ("Bumped when a new
challenge replaces the one being answered"), used at :115, :1266, :1554, :1557-1562
(`auth_generation`), :1564-1572 (`auth_result(conn, generation, …)`), :1710, :2034-2057
(`run_session`). The same idea reaches the app as `AuthenticationChallenge.attempt`
(`crates/fava-relay/src/context.rs:15`, "which connection to that relay this is"); its only reader
outside fava-relay is `examples/e2e/relay-auth/src/main.rs:460-488`, which asserts attempt numbers.
(`git grep -n -E '\.attempt|attempt:' master -- crates examples apps` hits only those.)

His words:

> why call it "generation" then if it means connection? why use such obscure meaningless words?

2026-08-31 18:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> “The rename”? You mean not using meaningless words like “generation” yes I want that done

2026-08-31 21:26, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

Verdict: SETTLED.

Work: delete, not rename. The next item removes the guard the counter exists for, so the field,
`auth_generation`, the generation half of `authenticating: Option<(u64, …)>` and `attempt` go with
it (a reconnect already drops the in-flight policy future, because `authenticating` is a local of
`run_session`, relay.rs:2011). Type: delete. Files: `fava-relay/src/relay.rs`, `context.rs`,
`fava-relay/src/tests.rs`, `examples/e2e/relay-auth/src/main.rs` + README (drop the attempt and
stale-ack scenarios). Size S. Risk low. Depends on nothing; do together with the next item. Plain
change, no OpenSpec. Hand-off: `fava-accounts/src/lib.rs:374-385,759-774` has a `wake_generation`
counter under the same word (fava-accounts area).

### authentication no protection around AUTH / under-validate (A9 guard, A10 checks)

Today: (a) a new challenge while an AUTH is being prepared or sent resets it and bumps
`generation` (relay.rs:1702-1714); a policy/sign result for an older challenge is dropped
(relay.rs:1569-1572, 2034-2039). (b) `Shared::authenticate` (relay.rs:824-841) refuses a policy
answer naming an account other than `required_account`, and re-checks the event fava's own
`AccountAuthenticationSigner` (`crates/fava/src/lib.rs:49-78`) built: pubkey, kind 22242,
`verify_id`, `verify_signature`, `relay` and `challenge` tags. A failure counts as a decline.

His words:

> what if we send auth to a wrong relay? who cares? this should simply not have any protection whatsoever because who the fuck cares, seriously, all this machinery is unnecessary I'm pretty sure

2026-09-02 22:21, Claude Code session `897fd61f-1354-46bb-b87b-247d2a26e349`. About a
compare-and-swap so the AUTH reaches the challenged connection.

> Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always

2026-09-02 05:12, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> if a developer wants to shoot themselves on the foot we need to let them do that

2026-07-28 21:29, Claude Code session `e818c1a1-a463-4012-8173-16fb56289f5a`.

Verdict: RULE-DECIDED. His words are about a sibling guard, but the rules decide both pieces
without him: AGENTS.md "Do not add safety machinery unasked" and "Do not add security guardrails
nobody asked for"; product.md "adds no limits of its own invention and no guards against the app
that uses it"; product A7 "the validation fava2 does because the protocol requires it is signature
and id verification of events accepted from relays". The AUTH event is produced by fava, not
received from a relay, and the relay verifies it anyway.

Work: (a) a new `AUTH` frame only replaces the stored challenge text; an AUTH already in flight
completes; if the relay refuses it, that is the relay's `OK` false and ends what waited with the
relay's message (A14), the case he called "who cares". (b) delete relay.rs:824-826 and 831-841;
the policy's `Authenticate { account }` and the signer's event are used as given. Type: delete.
Files: `fava-relay/src/relay.rs`, tests that assert the rejections (`fava-relay/src/tests.rs`,
relay-auth e2e "wire-enforced audit" scenarios). Size S. Risk low (a relay re-challenging during an
AUTH now refuses once instead of retrying). No dependency. Plain change. The spec's A9/A10 and the
relays spec's matching "not met" bullet (`docs/specs/relays.md:848`) must be updated in the same
change.

### authentication a send as Bob only on Bob's or an unauthenticated connection (A12)

Today: `Relay::send` (relay.rs:446) writes on the no-account relay's `Conn::Main` whoever it is
authenticated as; only an `OK` false `auth-required:` moves it (relay.rs:1836-1868) to a
`Conn::Author(author)` connection (relay.rs:71-78, 1925-1934). fava-publications always call
`relays.relay(relay)` = `relay_for(url, None)` (`fava-publications/src/lib.rs:1646-1647`,
`fava-relay-pools/src/lib.rs:39-47`), so a send never uses the `(URL, Bob)` read relay even when it
is authenticated as Bob.

His words:

> so essentially fava.publish(bobsBuilder), when routed, for whatever reason, to relay1, would try to go and find a relay1.com with state equal or below authenticated(bob) and, because none is found (because the relay1:authenticated(alice) simply does not match, it would create a new connection (i.e. relay1.com:connecting -> relay1.com:connected)

2026-09-01 15:50, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> This shit is unnecessarily complicated. Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account.
> …
> fava.publish(builder) signs builder’s event and publishes using relay1:authenticated(Alice) if one of exists, or relay1:unauth
> …
> fava.with_account(bob).publish(builder) signs/publishes with bob’s account on relay1:auth(bob) or relay1:unauth
> …
> Fava.publish(evt) signs builder’s event with bob and publishes on relay1:auth(Alice) or relay1:unauth

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`. Logged in as Alice;
the last line follows `Let evt = fava.with_account(bob).sign(builder)`.

> Oh, I see that you wanna publish as Bob in relay one dot com. Okay. I'm gonna fucking give you the relay one dot com that is authenticated as fucking Bob. Oh, I don't have one. Oh, but I have a relay one dot com that is un authenticated. Okay. I will fucking use that.

2026-09-03 06:23, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`.

Verdict: SETTLED. The spec called it hedged because the third 06:11 example puts Bob's signed event
on Alice's connection. That is not a conflict: in all three examples the connection follows the
*acting* account (current Alice, or `with_account(bob)`), never the event's author, and the rule
is the same "auth(acting) or unauth". The 06:24 "high-level, check against the code" hedge is on
mechanism, not on this rule.

Work: a send as acting account X picks, in order: the `(URL, X)` relay if the pool has it (it is
unauthenticated or authenticated as X by construction); else the no-account relay if its main
connection is unauthenticated or authenticated as X; else it creates `relay_for(url, X)`. AUTH for
a send is always as X. `Conn::Author`, `declined_authors`, `author_connection` and the main/author
branch of `on_ok` (relay.rs:1811-1868, with its `0/1/2/3` state encoding) are then dead: the
`(URL, X)` relay is the author connection. Type: code + delete. Files: `fava-relay/src/relay.rs`,
`fava-relay-pools/src/lib.rs` (a lookup "existing relay for URL usable by X"),
`fava-publications/src/lib.rs` (send site). Size M-L. Risk medium (connection choice for every
send; the relay-auth and publish-as-account e2e apps cover it). Depends on the next item (the
acting account must reach the send). Plain change is enough; it is the largest item here.

### authentication acting account vs author

Today: `PublicationState` stores `author` only (`fava-publications/src/lib.rs:606-617`); for a
signed `EventInput::Event` the scope's account is ignored (lib.rs:1341-1360); `Relay::send(event)`
takes no account (relay.rs:446) and AUTH for a send is as `send.event.pubkey`
(relay.rs:1529-1536, 1837).

His words:

> yes on storying RelayAccess instead of author.

2026-08-30 18:12, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`. Agreeing that a write
keeps the access it authenticates under, so a write parked across a restart still authenticates as
the account chosen for it.

(and the 2026-09-03 06:11 examples quoted in the previous item: `Fava.publish(evt)` of Bob's
signed event goes out on "relay1:auth(Alice) or relay1:unauth".)

Verdict: SETTLED. The only counter-text, 2026-09-10 08:21 "on relay becomes authenticated by
event.pubkey", is marked by him "just a gross/coarse example, not to be taken literally"; for a
builder the acting account and the author are the same anyway.

Work: a publication records the acting account (scope account, else current account at admission,
exactly as `options.account.or(accounts.current())` already resolves the author for builders at
lib.rs:1362-1365) and persists it with the publication; the relay send takes it
(`Relay::send(event, account)`). Type: code. Files: `fava-publications` (+ `-redb` store layout,
no migration: no compatibility), `fava-relay`, `fava` (`FavaHandle::publish` passes
`scope.account()`, lib.rs:335). Size M. Risk low-medium. Blocks the previous item. Plain change.

### authentication shipped policies and policy chain

Today: `crates/fava-relay/src/context.rs:27-38` has the `AuthenticationPolicy` trait and one
implementation, `Decline`; `Fava` takes one `Arc<dyn AuthenticationPolicy>`
(`crates/fava/src/lib.rs:93-99`). `git grep -n -E 'impl AuthenticationPolicy' master -- crates`
outside `tests`/`#[cfg(test)]` hits only `context.rs:34` (Decline).

His words:

> "Whether to authenticate to a relay is a decision only the app can make" => this is not completely correct, fava could (and should) provide some primitives to help
>
> for example fava could provide a primitive of "always_accept_authing_to_the_users_relays" which means that if the relay is in the user's 10002 or something like that we auto auth
>
> or "never_auth_to_blocked_relays_from_follows()"

2026-09-03 10:08, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

> 4. authentication policy as a constructable thing would be useful so that fava can ship some normal policies like "auto accept user's relays, etc. etc") and they are executed one by one, if a decision is returned by a policy that's the result, if no decision is made it continues to the next one, if none match it could have an explicit Fava::RelayAuthPolicy::Fallback({ always: 'reject' })

2026-09-07 08:34, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

> 4. ok. "user's relay" is up to the policy implementation to define, of course, but what I meant by that was whatever is in the user's nip-65.

2026-09-07 08:58, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`.

Verdict: SETTLED for the chain, the explicit fallback and the "user's NIP-65 relays" policy. The
second example ("never_auth_to_blocked_relays_from_follows") is a name only: whose blocked list
(the user's NIP-51 kind 10006, or the follows' lists) is not said, and fava2 has no lists support
(`git grep -n -E 'fava-lists|10006' master -- Cargo.toml crates` returns nothing; the same
command with `fava-follows` hits `Cargo.toml`). Per AGENTS.md "Never invent product surface", it is
not built until he defines it.

Work: (1) the policy answer gains "no decision" (e.g. `decide` returns a future of
`Option<AuthenticationDecision>`, or a third variant); (2) a chain type that is itself an
`AuthenticationPolicy`, so `Fava` keeps taking one policy (one door); `Decline` is the explicit
fallback at its end; (3) a shipped policy that authenticates as the challenge's account when the
relay is in that account's kind 10002 (read and write entries), reading it from fava-events; it lives in
`fava` (which owns fava-events, fava-accounts and the AUTH signer) unless a crate of its own is warranted by
product rule A5. Type: code. Files: `fava-relay/src/context.rs`, `fava/src/lib.rs` (or a new
module), tests, one e2e app (relay-auth) using the chain. Size M. Risk low. Depends on nothing;
the constructor item below decides only how an app passes it. Plain change.

### authentication A11: a read whose scope names no account

Today: `FavaHandle` passes `self.scope.account()` (None when unscoped) to subscriptions
(`crates/fava/src/lib.rs:367`), which read through `relay_for(url, None)`
(`fava-subscriptions/src/lib.rs:2828`); the policy then sees `required_account: None` and must find
an account itself. Publishing already resolves None to the current account
(`fava-publications/src/lib.rs:1362-1365`).

His words:

> This shit is unnecessarily complicated. Eliminate ALL other ways of specifying an account other than fava.with_account(bob). Not specifying it means it uses the current logged in account.

2026-09-03 06:11, Claude Code session `5d425901-2347-41ea-888a-e96b18eb0d90`.

> 2 yes, if a relay issues some authentication requirement because of a req the auth policy is enacted (with the account on the scope as the one the auth policy receives)

2026-09-11 18:11, Claude Code session `d79e31a4-8ffd-46b9-962f-8ad96cbc2317`.

Verdict: SETTLED. The 2026-09-01 15:39 "let the app auth policy determine what pubkey is used" is
kept: the policy still receives the account and decides; the 09-03 rule only fills in which
account it receives when the scope names none.

Work: resolve an unscoped read's account to the current account when the subscription is made (the
same moment and rule publishing uses; a later account switch does not move it, the corner case he
called not worth stalling on, 2026-08-31 10:39 and 2026-09-01 15:05). Logged out, it stays `None`
and the policy picks. Type: code. Files: `crates/fava/src/lib.rs` (one resolution point shared by
publish and subscribe). Size S. Risk low: a single-account app still has one connection per relay,
now keyed `(URL, current)`. Pair with the send item so a send as the current account finds that
relay. Plain change.

### authentication A6: a challenge nothing waits on

Today: `auth_wanted` (relay.rs:1537-1550) does not ask the policy on a connection with no required
account, no send and no open REQ or COUNT; the challenge is kept until one appears.

His words:

> I mean of course we should always be listening for auth challenges and applying the auth policy the app wants for it -- I mean, yeah, obviously

2026-08-31 10:29, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

> fava-auth is listening for changes to state connection of what it fucking cares about, like a relay saying "the relay is telling us it wants us to authenticate"
> an app policy fucking code runs which allows the app to tell fava "yes authenticate", "no, don't authenticate" or to not say anything and the relay status remains in authentication requested

2026-09-01 15:05, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

Verdict: SETTLED: a challenge runs the policy. The only such connection on master is one held by
`Relay::connect()` alone, so the change is small.

Work: drop the `reads`/`declined` gate for the no-account case (relay.rs:1537-1550); the policy is
asked once per challenge. Type: simplify. Files: `fava-relay/src/relay.rs`. Size S. Risk low.
Plain change.

### authentication A3: listing and answering the relays that are asking, outside the policy call

Today: the policy's future is the only way to answer; no `Defer` decision, no registry, no signal
(`git grep -n -E 'Defer|pending_challenges|PendingAuth' master -- crates` returns nothing;
`AuthenticationDecision` hits context.rs:20).

His words:

> About rendering the prompt; that’s what the auth policy should do, isn’t it?

2026-09-01 13:24, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> and it should just say that the app should be able to provide some way to decide to authenticate to a relay or not, but don't mandate a closure

2026-09-03 10:07, Claude Code session `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`.

Verdict: RULE-DECIDED. The 08-30 19:38 "Yes, fold it in." (Defer + pending-demand signal) and the
08-31 12:36 agreement came before his 09-01 13:24 and 09-03 10:07 words that the policy is how the
app decides. An app that shows a prompt keeps its own pending answers inside its policy; a fava
registry would be a second door to the same decision (AGENTS.md "one door per thing"; product
"One way to do a thing"). Which relays are asking comes from the relay's authentication status
(next item), not from a registry.

Work: none beyond the next item; spec A3 drops its Open line. Type: spec. Size S.

### authentication A18: authentication visible as relay status

Today: private. Public `Relay` API (relay.rs:307-487) has `connected() -> Live<bool>` and no
authentication accessor; `ConnState.auth`/`challenge` are private (relay.rs:80-103).

His words:

> * relay status [connected, authed, reconnecting, whatever]

2026-07-13 06:26, Codex session `019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`. An idea for an app UI.

> A relay has a fucking current connect state liek connecting, or disconnected or fucking authentication requested, and fucking garbage like that

2026-09-01 15:05, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> actually perhaps this should just be two different states at the relay level:
>
> connectivity status:
> DISCONNECTED = 1
> CONNECTING = 2
> CONNECTED = 3
> ... (I don't know if there are more states actually)
>
> authentication status:
> requested
> rejected
> authenticating
> authenticated
> ....
>
> sometjhing liek that?

2026-09-01 15:50, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> they just need to know i they tried to do something and it was stopped/limited by authentication, in which case they might listen for an authentication change in the relay status to retry

2026-09-01 22:07, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

> that's just rejected with a different reason

2026-09-01 14:39, Claude Code session `034e23e7-a971-407d-9e19-00326637f8f9`.

Verdict: SETTLED that a relay reports its authentication state beside its connection state; the
shape is agent-decided ("sometjhing liek that?" hedges only the list). Nothing he said asks for it
private; the 22:07 message keeps REQs and publications from carrying auth knowledge, which master
already does, and places the state "in the relay status". Product rule "Say what is" agrees.

Work: `Relay::authentication() -> Live<…>` with the states he listed (none/requested,
authenticating, authenticated(account), rejected with the relay's or policy's reason — one
rejected state, per 14:39), fed from the existing `ConnState.auth` + `challenge`. The relay-auth
e2e app shows it (an unused public API gets an app). Type: code. Files: `fava-relay/src/relay.rs`,
`lib.rs`, relay-auth app. Size M. Risk low. Best after the send rework (Author connections gone,
so one connection per `Relay` handle has one state). Plain change.

### authentication A2: `Fava::new` declines every challenge

Today: `Relay::new` installs `Decline` + `NoSigner` (relay.rs:307-315); `Fava::new` builds relays
with it (`crates/fava/src/lib.rs:84-90`).

His words: the 2026-09-07 08:34 quote above ("if none match it could have an explicit
Fava::RelayAuthPolicy::Fallback({ always: 'reject' })").

Verdict: NOT-A-THING. Declining when nothing decides is what his fallback says; it becomes the
chain's explicit end. No separate work.

### authentication A13: authenticating the main connection for a send also covers its REQs

Today: relay.rs:1895-1906 re-sends every REQ on the authenticated main connection.

His words:

> this is all too complicated and a bit bikeshedding -- can't we delay the "bob has active subscriptions but it was unauthed on r1.com, alice had to auth on that same websocket so now bob is authed as alice on the connection to r1.com"? it's such an obscure bug that I would prefer not to stall on this

2026-08-31 10:39, Claude Code session `114d085c-bdf3-440a-bb2f-3a56bffdbf09`.

Verdict: NOT-A-THING (he ruled it out of scope). No work.

### authentication pad: relay-refusal-reasons (`Refusal` enum)

Today: refusals are the relay's message string: `Sent::Refused { message }` (relay.rs:64-69),
`ReqState::Closed(message)`; `auth_required` splits on the first `:` (relay.rs:299-303).
`git grep -n -E 'enum Refusal|Refusal' master -- crates` returns nothing (`enum Sent` hits).

His words: none asking for a reason enum (searched `refusal|Refusal|machine.?readable|prefix|reason`
over both corpora; the nearest is the 2026-09-04 07:10 idea "Cancelled + reason" for publications,
and 2026-09-01 14:39 "that's just rejected with a different reason", which argue for a reason
string on one rejected state).

Verdict: RULE-DECIDED: no enum. Product "Say what is … leave interpretation to the app" and
AGENTS.md "Never invent product surface"; the only interpreter, the `auth-required` check, is
internal.

Work: remove the pad item. Type: doc (pad). Size S.

### authentication pad: strfry's `ERROR: ` prefix

Today: `auth_required` (relay.rs:299-303) matches only a message whose prefix before the first `:`
is exactly `auth-required`.

His words: none (corpus search `strfry|ERROR: ` hits no message about it).

Verdict: NOT-A-THING as far as I could verify. strfry's own source sends the bare prefix:
`RelayIngester.cpp` sends `"auth-required: event marked as protected"` (OK) and
`"auth-required: requested filter requires authentication"` (CLOSED), and neither
`RelayIngester.cpp` nor `RelayWriter.cpp` contains the text `ERROR` (fetched from
github.com/hoytech/strfry master this turn). I could not find where the `ERROR: auth-required:`
claim came from (no hit in `~/Work/fava`, `fava2`, `mosaico` sources or fava2 history); a write-
policy plugin can return any text, which would be that plugin's message, not strfry's.

Work: remove the pad item unless someone produces the frame. Type: doc (pad). Size S. If it does
turn up, the under-validate rule decides the fix: match `auth-required:` anywhere in the message.

### authentication pad: `Fava::with_transport_and_authentication` is the only AUTH door

Today: two constructors: `Fava::new` (WebSocket transport, `Relay::new` → `Decline`,
`crates/fava/src/lib.rs:84-90`) and `Fava::with_transport_and_authentication(accounts, events,
publications, transport, policy)` (:93-113). An app on the real WebSocket transport that wants
AUTH must build `WebSocketTransport` itself. fava-relay mirrors it: `Relay::new` (Decline +
`NoSigner`) and `Relay::with_authentication` (relay.rs:307-327); outside `Fava::new`, `Relay::new`
is used only in tests and READMEs (`git grep -n 'Relay::new(' master -- crates examples`:
fava-publications tests, fava-publications-redb :764, fava-relay-pools tests/README, fava-relay
tests).

His words:

> .auth_policies([
> AuthPolicy::AcceptUsersRelay.new(),
> AuthPolicy::RejectUsersBlockedRelays.new(),
> MyTUIApp::AuthPolicy.new()
> ])

2026-09-07 07:46, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. An illustrative startup
sketch: the policy is an assembly option like routers and stores, not tied to the transport.

Verdict: RULE-DECIDED: one way to assemble a `Fava`, where the policy is set without replacing the
transport (AGENTS.md "one door per thing"; product "One way to do a thing"; "No API kept for
tests" for `Relay::new`). The exact call shape (builder `.auth_policies(..)` or a parameter) rides
on the fava area's open question A2 (does the 2026-09-07 `.routers(..).stores(..)` builder still
bind); not asked again here. His Sep 24 "ok" to keep `Fava` cloneable does
not touch construction.

Work: after fava A2 is answered, one constructor that takes an optional transport and the policy
(the chain); delete the other. In fava-relay, one `Relay` constructor taking policy and signer;
delete `NoSigner` and the Decline-by-default constructor (callers pass `Arc::new(Decline)`).
Type: simplify + delete. Files: `crates/fava/src/lib.rs`, `fava-relay/src/{relay,context}.rs`,
every test/README constructor call. Size S-M (many call sites, mechanical). Risk low. Plain change.

## Simplify / cohesion

- `generation` guard + `attempt` field: machinery he said should not exist and a word he banned
  (relay.rs:99-101, 1557-1572, 2034-2057; context.rs:15). Delete (items above).
- AUTH event re-verification of fava's own signer output and the required-account mismatch check
  (relay.rs:824-841): a guard against the app/fava itself; AGENTS.md "no security guardrails nobody
  asked for". Delete.
- `Conn::Author`, `declined_authors`, `author_connection`, `on_ok`'s main/author branch with a
  numeric `0/1/2/3` encoding of `Auth` (relay.rs:71-78, 201-204, 1811-1868, 1925-1934): a second
  per-account connection mechanism beside the pool's `(URL, account)` relays. Deleted by the A12
  rework; the pool relay is the one per-account connection (one door).
- `Relay::new` vs `Relay::with_authentication` + `NoSigner` (relay.rs:307-327, context.rs:50-56),
  and `Fava::new` vs `Fava::with_transport_and_authentication`: two constructors each; `Relay::new`
  is otherwise used only by tests/READMEs. One constructor each.
- `RelayPool::{relay, relay_for, try_relay, try_relay_for}` (fava-relay-pools/src/lib.rs:39-57):
  `relay(url)` is `relay_for(url, None)`; two doors for one lookup. Relays area; hand off.
- `fava-accounts` `wake_generation` (lib.rs:374-385, 759-774): the banned word. fava-accounts area; hand
  off.
- Spec drift to fix with the work: spec A10 says a policy naming another account "counts as a
  decline", A12 describes Author connections, A18 says private; `docs/specs/relays.md:848,971`
  repeats the AUTH-check bullet.
- relay-auth e2e app asserts internal mechanics (attempt numbers, stale acknowledgements,
  "wire-enforced audit" of refused AUTH) rather than app-visible behavior; it shrinks with the
  deletions and gains the authentication status display.

## Summary

Counts: SETTLED 7 (generation, send-connection rule A12, acting account, shipped policies + chain,
A11 unscoped read = current account, A6 always ask the policy, A18 auth status visible);
RULE-DECIDED 4 (no AUTH protection/checks, A3 no registry/Defer, no refusal enum, one constructor);
OPEN 0; NOT-A-THING 3 (A2 Decline default, A13, strfry `ERROR: ` prefix as far as verifiable).

Order (smallest and independent first):
1. Delete the generation guard, `attempt`, and the AUTH checks (S; one change in fava-relay +
   relay-auth app).
2. A6: drop the "nothing waiting" gate (S; same crate, can ride with 1).
3. Pad: remove relay-refusal-reasons and the strfry item (doc).
4. Acting account recorded on publications and passed to `Relay::send`; unscoped reads resolve to
   the current account (M; publications, fava, fava-relay).
5. Send connection choice by acting account; delete `Conn::Author` and its bookkeeping (M-L;
   depends on 4).
6. `Relay::authentication()` status + relay-auth app display (M; after 5).
7. Policy "no decision", chain, NIP-65 policy (M; independent, any time).
8. One `Fava`/`Relay` constructor (S-M; after the fava A2 answer).

Only thing that needs him (optional, not blocking): what "never_auth_to_blocked_relays_from_follows"
means — the user's own blocked-relays list (NIP-51 kind 10006) or relays their follows blocked —
before that second shipped policy is built.
