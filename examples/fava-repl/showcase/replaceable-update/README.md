# replaceable-update

A "Following" screen: Alice follows Dave from the list the client shows, and Carol's unfollow,
built before her phone replaced her list, does not overwrite the newer list. Each list is one
author's kind-3 event. The module is [`fava_follows`](../../modules/fava_follows/README.md).

## How it works

Kind 3 is replaceable: for an author and kind, the newer `created_at` wins (equal times favour the
lower id). `FollowList::from(event)` keeps every row and the content of the list it edits, so Alice's
Follow changes one row and leaves the rest. An edit is stamped when it is built, and published as
built; fava does not merge it with a list it has not seen. Carol's late unfollow is older than her
phone's list, so the cache keeps the phone's list and the subscription never shows the older one.

## Run

The script reads `$relay`, the ordinary fixture's relay, which the test harness starts and passes
with `--var relay={relay}`. Run it through the harness:

```sh
tools/bazelw test //examples/fava-repl:fava_follows_scripts --test_arg=update_script_runs_against_the_ordinary_fixture
```
