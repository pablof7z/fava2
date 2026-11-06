# account-accounts

A new user gets a key, backs it up, signs in, and adds a second account. Nothing is published and
no relay is needed. The story is told in [`account`](../stories/account.md).

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/account-accounts/account-accounts.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_signer_local_scripts --test_arg=accounts_script_passes`.
