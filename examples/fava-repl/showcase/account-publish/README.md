# account-publish

Signing is separate from publishing: Alice signs a post, a publish with no signer publishes that
exact event, and a read on the relay returns it. The story is told in
[`account`](../../modules/account/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/cargow test -p fava-repl --test account publish_script_runs_against_the_ordinary_fixture
```

To run it by hand, start a relay and pass its address:
`cargo run -p fava-repl -- -c /dev/null --var relay=ws://127.0.0.1:7777 ./examples/fava-repl/showcase/account-publish/account-publish.fava`.
