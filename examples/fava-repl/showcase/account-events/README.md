# account-events

Alice's "my posts" column: one read whose author is the selected account, which follows her switch
to her project account. The module that gives the REPL the signer, with the Rust an app writes, is
[`fava_signer_local`](../../modules/fava_signer_local/README.md).

## How it works

The subscription's `authors` field holds `fava.current_pubkey()`, a live value that changes only
when the session logs in or out. A filter follows its live fields, so a switch changes the filter:
the subscription stops selecting the first account's notes, starts selecting the second's, and its
events become the second account's, with no new subscription and no polling.

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_signer_local_scripts --test_arg=events_script_runs_against_the_ordinary_fixture
```

To run it by hand, start a relay and pass its address:
`tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null --var relay=ws://127.0.0.1:7777 "$PWD/examples/fava-repl/showcase/account-events/account-events.fava"`.
