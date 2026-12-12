# Bundled commands

Each `<name>.fava` here is a command: `run!("<name>", args...)` runs it against the caller's
current variables. `$1`, `$2`, ... are its arguments. A file in the user commands directory with
the same name overrides the bundled one.

## Showcase preset

The interactive launcher loads `showcase.fava` at startup. It registers `/profile` with
one handler for every showcase. Editing uses the session's signed-in `$fava` and relay routes.
[Profile showcase](../showcase/profile/README.md)

## Setups

Each binds `$fava` and nothing else a script reads; the showcase scripts open with one:
`plain` (in-memory cache, no router), `plain-sqlite` (`$1` is the SQLite cache file), `debounced`
(plain, 2 s REQ debounce), `routed` (empty app, outbox and fallback routers) and `real-relays`
(public relays).

```text
run!("plain-sqlite", "/tmp/cache.db")
```

## People: `alice`, `bob`, `carol`

`run!("alice")` binds `$alice_signer`, a new `LocalSigner`, `$alice`, its public key, and
`$alice_profile`, the publication of her kind 0 profile (`Profile::new().set_name("Alice")`); `bob`
and `carol` do the same for `$bob_signer`/`$bob`/`$bob_profile` and
`$carol_signer`/`$carol`/`$carol_profile`. Each run makes a new person, logs in through
`$fava.log_in($<name>_signer)`, publishes their kind 0 profile, and returns the public key.

```text
run!("alice")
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

## `relays/ordinary`

`run!("relays/ordinary")` starts one independent disposable ordinary relay and returns
`{address, pid}` after it listens. The PID names the owner of its child and temporary config/database.
The command registers `hook!("on_exit", "pid_cleanup", <pid>)`; EOF, script failure and an
interrupted running statement clean it up. `$relay_ttl ?? 180` sets its absolute lifetime in seconds,
including while the REPL is active and after abrupt REPL death. Normal `tools/fava-repl` launch
supplies the declared fixture executable and support files.

```text
$local = run!("relays/ordinary")
$fava.subscribe({ kinds: 1 }).only_on_relays([$local.address]).start()
```

`run!("pid_cleanup", <pid>)` attempts SIGTERM; an owner already expired by TTL needs no action.

## `relays/auth`

`run!("relays/auth", <mode>)` starts one independent disposable loopback NIP-42 scripted relay
(`require-read` default, `partial-proactive`, `require-write`, or `reject-auth`), registers
`hook!("on_exit", "pid_cleanup", <pid>)`, and returns the relay URL string. `$relay_ttl ?? 180`
bounds its absolute lifetime in seconds.

```text
$r = run!("relays/auth", "require-read")
$fava.subscribe({ kinds: 1 }).only_on_relays([$r]).start()
```

## `relays/liveness`

`run!("relays/liveness", <mode>)` starts one independent disposable loopback WebSocket liveness
relay (`responsive` default, `silent-first-req`, or `blackhole-dial`), registers
`hook!("on_exit", "pid_cleanup", <pid>)`, and returns `{address, pid, state_file}`.
`state_file` holds live JSON counters (`tcp_accepts`, `ws_connections`, `req_connections`,
`reqs_received`, `pings_received`, `pongs_sent`, `silenced_sockets`, `events_stored`).
`$relay_ttl ?? 180` bounds its absolute lifetime in seconds.

```text
$r = run!("relays/liveness", "silent-first-req")
$fava.subscribe({ kinds: 1 }).only_on_relays([$r.address]).start()
```

## `blossom`

`run!("blossom")` makes sure `$blossom` is defined and returns it. A `$blossom` already bound (by
`--var blossom=..` or an earlier statement) is kept and nothing is asked. Otherwise it asks
"Blossom server to be used" with Primal Blossom and Blossom Band as options, or any URL typed. In a
script with nobody to ask it fails.

```text
run!("blossom")
$fava.blossom_list($blossom, $alice).send()
```

## `blossom/server`

`run!("blossom/server")` starts one independent disposable loopback Blossom (BUD-01/BUD-02) server
and returns `{address, pid}` after it listens. Pass an optional `$1` flags string to enable
deterministic fault modes (`--require-auth-get`, `--require-auth-list`, `--corrupt-get`,
`--status-get <code>`). The command registers `hook!("on_exit", "pid_cleanup", <pid>)`; EOF, script
failure, and an interrupted statement clean it up. `$blossom_ttl ?? 180` sets its absolute lifetime
in seconds.

```text
$srv = run!("blossom/server")
$fava.blossom_upload($srv.address, UploadSource::bytes("hello")).content_type("text/plain").send()
```

## `net/offline` and `net/online`

`run!("net/offline")` calls `$net.offline()`; `run!("net/online")` later calls
`$net.online()`. The default `init.fava` binds `$net`.

```text
run!("net/offline")
# inspect or work offline
run!("net/online")
```
