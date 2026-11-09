# Bundled commands

Each `<name>.fava` here is a command: `run!("<name>", args...)` runs it against the caller's
current variables. `$1`, `$2`, ... are its arguments. A file in the user commands directory with
the same name overrides the bundled one.

## Setups

Each binds `$fava` and nothing else a script reads; the showcase scripts open with one:
`plain` (in-memory cache, no router), `plain-sqlite` (`$1` is the SQLite cache file), `debounced`
(plain, 2 s REQ debounce), `routed` (empty app, outbox and fallback routers) and `real-relays`
(public relays).

```text
run!("plain-sqlite", "/tmp/cache.db")
```

## People: `alice`, `bob`, `carol`

`run!("alice")` binds `$alice_signer`, a new `LocalSigner`, and `$alice`, its public key; `bob` and
`carol` do the same for `$bob_signer`/`$bob` and `$carol_signer`/`$carol`. Each run makes a new
person. They touch no `$fava`, log nobody in and return the public key.

```text
run!("alice")
$fava.log_in($alice_signer)
```

## `relay`

`run!("relay")` makes sure `$relay` is defined and returns it. A `$relay` already bound (by
`--var relay=..`, which is how the test harness passes its relay, or by an earlier statement) is
kept and nothing is asked. Otherwise it asks "Relay to be used" with the Damus and Primal relays as
options, or any URL typed. In a script with nobody to ask it fails. A showcase script that reads
`$relay` opens with it.

```text
run!("relay")
$fava.subscribe({ kinds: 1 }).only_on_relays([$relay]).start()
```

## `net/offline` and `net/online`

`run!("net/offline")` calls `$net.offline()`; `run!("net/online")` later calls
`$net.online()`. The default `init.fava` binds `$net`.

```text
run!("net/offline")
# inspect or work offline
run!("net/online")
```
