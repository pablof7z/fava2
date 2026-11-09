# offline-first

Alice posts while the network is down. A subscription restricted to the intended relay shows the
note before that relay accepts it. A newly opened subscription and a query with the same restriction
show it too. When the network returns, delivery completes with nothing for the app to redo.
The module is [`network`](../../modules/network/README.md).

## How it works

`Network` wraps the WebSocket transport. `offline()` closes the open connections and fails every
connect with "offline", so the relay goes `Retrying` with `connect_error()` saying `offline`, as it
would for an unplugged cable. `publish(..).start()` saves the publication before any network
operation and returns its id. `fava-publications` supplies the event cache with its current intended
relays, so `.only_on_relays([$relay])` admits the note while publishing there remains pending.
The script checks the already-open `$first`, the newly opened `$mine`, and a one-shot query before
calling `online()`. The publication still has no relay answer or acceptance. `$mine` also uses
`use_relays(false)`, which opens no REQ and leaves relay-specific cache admission in place.

`online()` stops refusing; the relay's next connect succeeds, it writes again every REQ and send it
still holds, and the relay answers `Accepted`. Both subscriptions retain the note. A second `Fava`
with its own cache then finds it on the relay, proving delivery independently of the optimistic
reads.

Signing is asynchronous, so the record's `sig` is `null` for a moment after `start()`; the script
waits for it. A publish needs a logged-in signer that is the event's author: with none, `start()` fails
with `NoSigner`.

## Run

```sh
tools/bazelw test //examples/fava-repl:network_scripts
```

By hand, with the harness's relay:

```sh
tools/bazelw run //examples/fava-repl:with-relay -- ordinary --var 'relay={relay}' \
  < examples/fava-repl/showcase/offline-first/offline-first.fava
```

## Reconnecting takes the relay's backoff

A relay waits 200 ms after its first failed connect, doubling after each failure, to 5 minutes. In this
script the network is down for a moment, so `online()` is followed by a reconnect at once. After a long
outage it is not: measured with the harness's relay, 40 seconds offline left the relay 11 seconds from
its next attempt (reconnected 51 seconds after the network dropped). An hour offline can leave up to
5 minutes. `online()` does not shorten the wait.
