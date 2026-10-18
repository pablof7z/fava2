# publication-progress

Inspect current publication facts. `/publication publish` signs and submits an event;
`/publication show <number>` explicitly reads its current `PublicationRecord`: event id, signature
presence, targets, exact relay answers/messages, `routing_finished` and `stopped`.

```sh
examples/e2e/publication-progress/run.sh < examples/e2e/publication-progress/scripts/progress.txt
```

Set `FAVA_E2E_ORDINARY_RELAY_BIN` to the declared ordinary relay executable. The shared fixture
provides accepting/refusing relay URLs. Supplying `--relay` sets exclusive destinations; omitting
it uses the installed fallback router targeting those two relays.

```text
$alice = /key generate
/account add-signer $alice.secret_key
/account select $alice.public_key
$sent = /publication publish "hello" --kind 1 --relay $env.FAVA_E2E_ACCEPT_URL
/publication show $sent.publication
```

Repeat `show` manually to inspect later answers. This demo has no progress polling, completion
policy, synthesized published/terminal state or fake change signal. Its script checks synchronous
submission and snapshot facts; it does not claim to prove asynchronous relay acceptance or refusal.
Delivery and exact answers are covered separately by the owner tests and relay-backed examples.
