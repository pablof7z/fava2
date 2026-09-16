## Purpose

The account vertical's one REPL: generate keys, log in and manage accounts, watch accounts across lines, sign, and publish and read an account's profile and relay list on named relays, all through fava2's public API. It replaces `examples/e2e/live-identities`.

## ADDED Requirements

### Requirement: Keys are generated in the REPL
`/key generate` SHALL create a new key pair and return `{ public_key, secret_key }`, with the public key as `npub` and the secret key as a secret.

#### Scenario: Two generated keys differ
- **WHEN** a script runs `$a = /key generate` and `$b = /key generate`
- **THEN** `/expect-failure /expect $a.public_key $b.public_key` succeeds

### Requirement: Account commands are the Accounts transitions
Every account transition and read SHALL act through `Accounts`, reached through the view's `accounts()`, and `/account sign` SHALL sign through the view's `sign`. No `/account` command SHALL use a `Fava` account forwarder. The account app SHALL offer:
- `/account log-in <secret_key>`: attaches a local signer for the key and makes it the current account in one transition, and returns `{ public_key }`;
- `/account add-signer <secret_key>`: attaches a local signer for the key without changing the current account, and returns `{ public_key }`;
- `/account add <public_key>`: makes the account known without a signer, and returns `{ public_key }`;
- `/account select <public_key>`: makes a known account current, and returns `{ current }`;
- `/account clear-current`: leaves no current account and keeps every account, and returns `{ current: null }`;
- `/account remove <public_key>`: removes the account and its signer, and returns `{ public_key }`. When that account was current, none is current afterwards;
- `/account list`: returns `{ revision, current, accounts }` read from one level of the accounts' live value, with accounts in public-key order. Each account SHALL carry `public_key` and one signer field, named by the call `signer-encryption` settles:
  - under option A, `has_signer`, the value of `Account::has_signer()`;
  - under option B, `can_sign`, the current value of `account.can(Operation::Sign)`.

The scenarios below write the option A field; under option B each `has_signer` reads `can_sign`.

#### Scenario: Logging in two accounts and selecting
- **WHEN** a script logs in `$alice` then `$bob`, runs `/account select $alice.public_key`, and binds `$l = /account list`
- **THEN** `/expect $l.current $alice.public_key`, `/expect $l.accounts.0.has_signer true` and `/expect $l.accounts.1.has_signer true` succeed

#### Scenario: Logging in is one transition
- **WHEN** a fresh app runs `/account log-in $bob.secret_key` and binds `$l = /account list`
- **THEN** `/expect $l.revision 1` and `/expect $l.current $bob.public_key` succeed

#### Scenario: Adding a signer does not select it
- **WHEN** a fresh app runs `/account add-signer $alice.secret_key` and binds `$l = /account list`
- **THEN** `/expect $l.current null`, `/expect $l.accounts.0.public_key $alice.public_key` and `/expect $l.accounts.0.has_signer true` succeed

#### Scenario: Selecting an unknown account fails
- **WHEN** a script runs `/account select` with a generated key that was never added
- **THEN** the line fails naming `UnknownAccount`

#### Scenario: Selecting the current account changes nothing
- **WHEN** `$alice` is current, a script binds `$before = /account list`, runs `/account select $alice.public_key`, and binds `$after = /account list`
- **THEN** `/expect $after.revision $before.revision` succeeds

#### Scenario: Removing the current account clears it
- **WHEN** a script logs in `$bob`, runs `/account remove $bob.public_key`, and binds `$l = /account list`
- **THEN** `/expect $l.current null` succeeds, and a reference to `$l.accounts.0` fails the line

#### Scenario: An added account has no signer
- **WHEN** a script runs `/account add $carol.public_key` with no other account, and binds `$l = /account list`
- **THEN** `/expect $l.accounts.0.has_signer false` succeeds

### Requirement: Accounts are watched across lines
- **`/account watch`** SHALL keep a live view of the accounts in the session and return `{ watch, revision, current, accounts, closed }`, where `watch` is the number later lines name it by and the rest is one level, with accounts as in `/account list`.
- **`/account changed <watch>`** SHALL wait for that watch's next change, reread one level, and return `{ watch, revision, current, accounts, closed }`.
  - **Coalescing.** Transitions made since the watch last read SHALL be seen as one change showing the latest level.
  - **Independence.** Reading one watch SHALL NOT consume another watch's change.
  - **Closure.** `closed` SHALL be true once the accounts' live value is closed. The session SHALL then stop holding the watch, so a later `/account changed` on it fails naming the watch.
- **Numbers.** A `<watch>` with no account watch SHALL fail as the `e2e-repl` requirement "An account watch is kept across lines by number" says.

#### Scenario: Two watches see a burst of transitions
- **WHEN** a fresh app runs `$one = /account watch` and `$two = /account watch`, then `/account add-signer $alice.secret_key`, `/account select $alice.public_key`, `/account add-signer $bob.secret_key`, `/account select $bob.public_key`, `/account clear-current`, `/account select $alice.public_key` and `/account sign "hello from alice" --as $alice.public_key`, then binds `$c1 = /account changed $one.watch` and `$c2 = /account changed $two.watch`
- **THEN** `/expect $one.revision 0`, `/expect $c1.revision 6`, `/expect $c1.current $alice.public_key`, `/expect $c2.revision 6` and `/expect $c2.current $alice.public_key` succeed

#### Scenario: A watch sees an added account
- **WHEN** after that burst a script runs `/account add $carol.public_key` and binds `$c1 = /account changed $one.watch` and `$c2 = /account changed $two.watch`
- **THEN** `/expect $c1.revision 7` and `/expect $c2.revision 7` succeed

#### Scenario: Shutdown closes every watch once
- **WHEN** after `/account remove $alice.public_key` and one `/account changed` on each watch, a script runs `/shutdown`, then binds `$f1 = /account changed $one.watch`, `$f2 = /account changed $two.watch`, `$l = /account list`, `$s = /expect-failure /account select $bob.public_key` and `$g = /expect-failure /account sign hi --as $bob.public_key`
- **THEN** `/expect $f1.closed true`, `/expect $f1.revision 8`, `/expect $f2.closed true`, `/expect $f2.revision 8` and `/expect $l.revision 8` succeed
- **AND** `$f1` holds exactly two accounts: `/expect $f1.accounts.1.public_key $f1.accounts.1.public_key` succeeds and `/expect-failure /expect $f1.accounts.2.public_key none` succeeds
- **AND** `$s.message` and `$g.message` name `Closed`: `$bob` is known, has a signer and is not current, so the select would otherwise commit
- **AND** `/expect-failure /account changed $one.watch` succeeds

### Requirement: Signing uses the current account or the one named
`/account sign <content> [--kind <number>] [--as <public_key>]` SHALL sign a new event and return `{ id, author, kind, created_at, content }`.
- **Kind.** Kind 1 when `--kind` is absent.
- **Account.** It SHALL sign as the `--as` account, or the current account without `--as`, and SHALL NOT change which account is current.
- **Nothing else.** It SHALL create no publication and no relay work.
- **No signer.** Signing as an account with no signer SHALL fail naming the refusal `signer-encryption` defines: `NoSigner` under option A.

#### Scenario: Signing as another account
- **WHEN** `$alice` is current, `$bob` is logged in, and a script runs `$e = /account sign hi --as $bob.public_key` and `$l = /account list`
- **THEN** `/expect $e.author $bob.public_key` and `/expect $l.current $alice.public_key` succeed

#### Scenario: Signing with no current account fails
- **WHEN** a script runs `/account clear-current` and then `/account sign hi`
- **THEN** the line fails naming `NoCurrentAccount`

#### Scenario: Signing as an account without a signer fails
- **WHEN** a script runs `/account add $carol.public_key` and `/account sign hi --as $carol.public_key`
- **THEN** the line fails naming the no-signer refusal (`NoSigner` under option A)

#### Scenario: A signed event is not published
- **WHEN** a script logged in as `$dave`, against the ordinary fixture, runs `$e = /account sign "{\"name\":\"Dave\"}" --kind 0`, then binds `$c = /profile show` and `$r = /profile show $dave.public_key --relay $env.FAVA_E2E_RELAY_URL --no-cache`
- **THEN** `/expect $e.author $dave.public_key`, `/expect $c null` and `/expect $r null` succeed

### Requirement: Publishing commands write to the named relays and return every answer
Every publishing command SHALL take one or more `--relay <url>` and an optional `--as <public_key>`.
- **Publishing.** It SHALL publish as that account, or the current account, to exactly those relays.
- **Returning.** It SHALL return once every destination relay has answered, with `{ event_id, accepted, destinations: [url], answers: [{ relay, accepted, message }] }`. Each answer SHALL correspond to an actual relay answer, and `accepted` SHALL be true only when every destination accepted.
- **No relay given.** Without `--relay`, the command SHALL be asked for one interactively, and fail in a script.

#### Scenario: Publishing to the fixture relay
- **WHEN** a logged-in script runs `$p = /profile set --name Bob --relay $env.FAVA_E2E_RELAY_URL` against the ordinary fixture
- **THEN** `/expect $p.accepted true` and `/expect $p.answers.0.accepted true` succeed

#### Scenario: A script that names no relay fails
- **WHEN** a logged-in script runs `/profile set --name Bob`
- **THEN** the line fails naming `relay`, and nothing is published

### Requirement: Reading commands ask only the named relays
Every reading command SHALL take zero or more `--relay <url>` and an optional `--no-cache`.
- **With relays.** It SHALL ask exactly those relays and return once each has sent EOSE or closed the request.
- **Without relays.** It SHALL ask no relay and return at once.
- **Cache.** With `--no-cache` it SHALL neither read nor write the event cache, so it shows only what the named relays return; with no relays, it shows nothing.

#### Scenario: A read with no relays shows only what this process holds
- **WHEN** a script runs `$r = /profile show $carol.public_key` for a key this process never saw
- **THEN** the line returns at once, and `/expect $r null` succeeds

### Requirement: An account's profile is set and read
- **`/profile set [--name <text>] [--about <text>] [--picture <url>]`** SHALL be a publishing command. It SHALL publish a NIP-01 kind 0 profile holding exactly the fields given, replacing the account's whole profile.
- **`/profile show [<public_key>]`** SHALL be a reading command. It SHALL return the newest profile of that account, or of the current account without a public key, as `{ public_key, name, about, picture, created_at }`, or `null` when there is none. Without a public key and with no current account, it SHALL fail naming `NoCurrentAccount`.

#### Scenario: A profile set is shown at once
- **WHEN** a logged-in script runs `/profile set --name Bob --relay $env.FAVA_E2E_RELAY_URL` and then `$s = /profile show`
- **THEN** `/expect $s.name Bob` succeeds

#### Scenario: The relay holds the profile
- **WHEN** after that publication the script runs `$r = /profile show $bob.public_key --relay $env.FAVA_E2E_RELAY_URL --no-cache`
- **THEN** `/expect $r.name Bob` succeeds

#### Scenario: An account with no profile on the relay
- **WHEN** a script runs `$r = /profile show $carol.public_key --relay $env.FAVA_E2E_RELAY_URL --no-cache` for a key that never published
- **THEN** the line returns once the relay has sent EOSE, and `/expect $r null` succeeds

### Requirement: An account's relay list is set and read
- **`/relay-list set [--read <url>]... [--write <url>]...`** SHALL be a publishing command. It SHALL publish a NIP-65 relay list of exactly the URLs given; a URL given to both SHALL be listed for reading and writing.
- **`/relay-list show [<public_key>]`** SHALL be a reading command. It SHALL return the newest relay list as `{ public_key, relays: [{ url, read, write }] }` with relays in URL order, or `null`, with the same account rule as `/profile show`.

#### Scenario: A relay list round trip through the relay
- **WHEN** a logged-in script runs `/relay-list set --read wss://r.example --write wss://r.example --read wss://s.example --relay $env.FAVA_E2E_RELAY_URL`, then `$l = /relay-list show $bob.public_key --relay $env.FAVA_E2E_RELAY_URL --no-cache`
- **THEN** `/expect $l.relays.0.read true`, `/expect $l.relays.0.write true`, `/expect $l.relays.1.read true` and `/expect $l.relays.1.write false` succeed
