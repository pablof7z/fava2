# replaceable-update

A "Following" screen: Alice follows Dave from the list the client shows, and Carol's unfollow,
built before her phone replaced her list, does not overwrite the newer list. Each list is one
author's kind-3 event. The story is told in
[`replaceable_update`](../../modules/replaceable_update/README.md).

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/cargow test -p fava-repl --test replaceable_update update_script_runs_against_the_ordinary_fixture
```
