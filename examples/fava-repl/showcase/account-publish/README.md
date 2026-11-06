# account-publish

Signing is separate from publishing: Alice signs a post, a publish with no signer publishes that
exact event, and a read on the relay returns it. The module that gives the REPL the signer, with
the Rust an app writes, is [`fava_signer_local`](../../modules/fava_signer_local/README.md).

## How it works

`signer.sign(draft)` returns a finished event: author, time, id and signature. `publish` takes
either a draft or an event. A draft is finalized and signed as the publishing session; an event is
sent as it is, so its id and signature are the ones the script signed. The publication is saved
first, then delivered to the relays chained on it, and enters the event cache by the same path as an
event a relay sends, which is why a subscription on the relay finds it.

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_signer_local_scripts --test_arg=publish_script_runs_against_the_ordinary_fixture
```

To run it by hand, start a relay and pass its address:
`tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null --var relay=ws://127.0.0.1:7777 "$PWD/examples/fava-repl/showcase/account-publish/account-publish.fava"`.
