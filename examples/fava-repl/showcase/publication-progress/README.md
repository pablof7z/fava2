# publication-progress

Alice posts, and the client shows what happened to each post: signed, which relays took it, which
refused and why, where the routers sent it, and a post she cancels. The module is
[`fava_publications`](../../modules/fava_publications/README.md).

## How it works

`publish(..).start()` saves a publication record first and returns its id; signing and delivery
follow, and the record is a live value. The record holds the event, its targets (the relays named
with `only_on_relays`, or the session's relays plus the ones the routers report as routing
proceeds) and each relay's first answer, `Accepted` or `Refused` with the relay's own message.
`is_terminal()` is true when the publication was stopped, or the event is signed, routing finished
and every target has answered. Retrying publishes the same signed event again as a new publication.
`stop_publication` ends delivery and leaves the record readable, marked `stopped`.

## Run

The script needs the `publication-progress` fixture profile: a relay that accepts events, one that
refuses them and an indexer, passed with `--var accept`, `refuse` and `indexer`. The test harness
starts them. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_publications_scripts --test_arg=progress_script_runs_against_the_publication_progress_fixture
```
