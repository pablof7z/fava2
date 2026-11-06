# offline-first

Alice posts while the network is down, and fava2 treats it as an ordinary state: the post is
accepted, reads show it, nothing is delivered, and when the network returns delivery completes with
nothing for the app to redo. The module is [`network`](../../modules/network/README.md).

## How it works

`Network` wraps the WebSocket transport. `offline()` closes the open connections and fails every
connect with "offline", so the relay goes `Retrying` with `connect_error()` saying `offline`, as it
would for an unplugged cable. `publish(..).start()` saves the publication before any network
operation and returns its id; the post goes to the event cache, so a read that uses no relay
(`use_relays(false)`) and a `query` both return it. It stays in the publication record with no relay
answer. `online()` stops refusing; the relay's next connect succeeds, it writes again every REQ and
send it still holds, and the relay answers `Accepted`. A second `Fava` with its own cache then finds
the note on the relay.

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
