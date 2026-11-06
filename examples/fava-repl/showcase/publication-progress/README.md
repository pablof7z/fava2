# publication-progress

Alice posts, and the client shows what happened to each post: signed, which relays took it, which
refused and why, where the routers sent it, and a post she cancels. The story is told in
[`publication_progress`](../../modules/publication_progress/README.md).

## Run

The script needs the `publication-progress` fixture profile: a relay that accepts events, one that
refuses them and an indexer, passed with `--var accept`, `refuse` and `indexer`. The test harness
starts them. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:publication_progress --test_arg=progress_script_runs_against_the_publication_progress_fixture
```
