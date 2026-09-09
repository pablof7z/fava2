# live identities

A small command-driven application for creating disposable Nostr identities,
observing the complete Accounts level, selecting and removing identities, and
signing local events. It never prints secret keys or performs network I/O.

Run it from the registered Cargo workspace:

```sh
tools/cargow run -p fava2-live-identities
```

Or run it directly with Bazel:

```sh
tools/bazelw run //examples/e2e/live-identities:live-identities
```

Commands:

```text
new <name>
select <name>
clear
remove <name>
sign <name> <message>
list
help
quit
```

`new` generates an in-memory Nostr key pair and retains only its public key in
the app's name index. Two independently attached `Live<AccountsSnapshot>`
readers await `changed()` and independently render their own current
`snapshot()` without a command-to-render barrier. Bursts may coalesce and a
snapshot may repeat a revision already read. Each reader reports closure only
when `changed()` returns `Closed`, while the final snapshot remains readable.
Selecting the already-current identity
demonstrates an idempotent input: its revision does not change and no
notification is awaited. Blocking stdin runs on a dedicated thread, so it
cannot stall either observer on the Tokio executor. `sign` creates a real
signed event locally but does not publish it.
