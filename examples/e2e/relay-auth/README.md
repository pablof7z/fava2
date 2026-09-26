# relay-auth

NIP-42 authentication where the script is the app's policy, driven from a REPL. A relay
that challenges asks the app's policy, which here waits as a numbered prompt until a line
answers it: authenticate as an account, or decline. Meanwhile the read, publication or send
that caused the challenge stays held, so you can watch what waits for what. The commands are
the shared ones of [`e2e-repl`](../../crates/e2e-repl/README.md) (`/key`, `/account`) plus
`/auth`, `/signed`, `/publication`, `/send` and `/read`.

```sh
examples/e2e/relay-auth/run.sh                                   # a person types
examples/e2e/relay-auth/run.sh < examples/e2e/relay-auth/scripts/auth.txt
```

`run.sh` starts the `auth-matrix` fixture profile (it needs `FAVA_E2E_NIP01_WIRE_BIN`, the
prepared NIP-01 verifier) and gives the REPL five loopback relays, each a real NIP-42 relay
that verifies every AUTH event's id, signature, challenge and relay tags:

| Variable | The relay |
| --- | --- |
| `$env.FAVA_E2E_AUTH_ACCEPT_URL` | accepts a valid AUTH and resumes the exact request that waited, on the same socket |
| `$env.FAVA_E2E_AUTH_DECLINE_URL` | challenges and refuses writes with `auth-required:`; the run fails if any AUTH reaches it |
| `$env.FAVA_E2E_AUTH_REJECT_URL` | answers a valid AUTH `error: authentication rejected by policy` |
| `$env.FAVA_E2E_AUTH_RESTRICTED_URL` | answers a valid AUTH `restricted: pubkey not permitted by policy` |
| `$env.FAVA_E2E_AUTH_STALE_URL` | closes the first connection while its decision is pending; on the second, sends a replacement challenge while the AUTH is in flight |

## A session

```text
> $alice = /key generate
> /account add-signer $alice.secret_key
> /account select $alice.public_key
> $read = /read open $env.FAVA_E2E_AUTH_ACCEPT_URL --kind 1 --limit 1
> $ask = /auth next
{"prompt":1,"relay":"ws://127.0.0.1:…","attempt":1,"required_account":null}
> /auth allow $ask.prompt $alice.public_key
> /read wait $read.read
{"read":1,"events":[]}
```

`/read open` returns at once; the relay's challenge then waits at `/auth next`, and the read
resumes when `/auth allow` answers it. An unbound read (`required_account` null) may be
answered as any account; a send whose event has an author names that author.

## The Rust behind it

The policy is the one app-supplied piece. It is given to the builder, and the REPL engine lets
an app choose it through `Commands::auth_policy`:

```rust
impl AuthenticationPolicy for AskTheScript {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let (answer, decision) = oneshot::channel();
        let _ = self.0.send(Prompt { challenge, answer });
        Box::pin(async move { decision.await.unwrap_or(AuthenticationDecision::Decline) })
    }
}
```

A challenge carries the relay, its text, the attempt and the account the relay requires;
the decision is `Authenticate { account }` or `Decline`. Reads are `scoped(..).subscribe(..)` on
explicit relays, publications are `scoped(..).publish(..)` with a builder or a signed event,
and a raw send is `fava.relays().relay(url, None).send(event)`. Waiting is
`e2e_repl::wait_until` on a `Live`.

## Commands

```text
/auth next                                  wait for the next challenge and take it
/auth allow <prompt> <account>              answer: authenticate as this account
/auth decline <prompt>                      answer: decline
/auth cancelled <prompt>                    wait until the decision is no longer awaited; a late answer is rejected
/auth idle                                  no challenge is waiting
/signed create <secret_key> <content> --kind <n>
                                            sign outside Accounts and keep the event
/publication publish <content> --kind <n> --relay <url> [--as <account>]
/publication publish-signed <event_id> --relay <url>
/publication wait <publication> [--answered]
/send start <relay> <event_id>              Relay::send, returns at once
/send settled <send>                        the relay's answer
/send unsettled <send> --ms <n>             fails if it settles within the time
/read open <relay> --kind <n> [--author <key>] [--limit <n>]
/read wait <read>                           until EOSE; the events that relay sent
/read release <read>                        drop it and wait until the relay disconnects
/account list --account <key>               one account's `can_sign`
```

## Automated run

`scripts/auth.txt` runs seven scenarios against the `auth-matrix` profile:

- **Isolation.** A read whose decision is pending does not hold back Bob's author-bound
  publication: it authenticates as Bob and is accepted. The read then authenticates as Alice
  and shows exactly Bob's event, which that relay sent.
- **Signer availability.** A send whose author is known without a signer stays unsettled for
  500 ms after the policy decided, then is accepted once `Accounts` attaches the signer.
- **Foreign author.** A signed event whose author is absent from Accounts reaches the policy
  with that author as the required account, is declined, and the send is refused with the
  relay's `auth-required:` answer. The fixture fails the run if any AUTH arrives.
- **Relay rejection and `restricted:`.** The send is refused with the relay's own answer to
  the AUTH, and the policy is not asked again.
- **Cancellation.** Releasing a read that holds the relay's last handle cancels its pending
  decision; a late answer is rejected.
- **Stale results.** A connection that ends with a decision pending leaves a decision that
  is no longer awaited. A replacement challenge sent while an AUTH is in flight asks the policy
  nothing, and the AUTH's acknowledgement resumes the exact REQ, which gets EOSE.

Cargo: `cargo test -p fava2-relay-auth --locked --test e2e`, with `FAVA_E2E_NIP01_WIRE_BIN`
naming the prepared verifier (`cargo build -p e2e-support --locked --bin nip01_wire`,
[testing](../../../docs/testing.md)). Bazel: `//examples/e2e/relay-auth:e2e`. Both pipe
`scripts/auth.txt` to the binary under `run-supervised.py` with the `auth-matrix` profile
and fail if any script line did not run, so a person runs what the suite checks.
