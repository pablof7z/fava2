# Bundled commands

Each `<name>.fava` here is a command: `run!("<name>", args...)` runs it against the caller's
current variables. `$1`, `$2`, ... are its arguments. A file in the user commands directory with
the same name overrides the bundled one.

## `showcase/*`

Setups the showcase scripts open with; each binds `$fava` and nothing else a script reads:
`showcase/plain` (in-memory cache, no router), `showcase/plain-sqlite` (`$1` is the SQLite cache
file), `showcase/debounced` (plain, 2 s REQ debounce), `showcase/routed` (empty app, outbox and
fallback routers) and `showcase/real-relays` (public relays).

```text
run!("showcase/plain-sqlite", "/tmp/cache.db")
```

## `print`

Needs `$hello` bound. Takes `$1`, any value. Returns `"hello <$hello>, <$1>"`.

```text
$hello = "world"
run!("print", "bob")
# "hello world, bob"
```

## `new-profile`

Needs `$fava`, a `Fava` with routers that choose relays for the publication. Takes `$1`, a
profile object that must have a `name` (`{ name: "alice", about: "..." }`); without one the call
fails before anything is published. The object's JSON is the kind 0 content.
Generates a `LocalSigner`, publishes the kind 0 as that signer (`with_session`, so the logged-in
session is untouched), and returns the signer. It also leaves `$__profile_name`,
`$__profile_signer` and `$__profile_publication` bound.

```text
$alice = run!("new-profile", { name: "alice" })
$alice.public_key()
```

The command only starts the publication: it returns once the publication is initiated, not once a
relay accepts it. Acceptance is read from `$__profile_publication`
(`$fava.publication($__profile_publication)`), or by reading the kind 0 back from a relay.
