# account-accounts

A new user gets a key, backs it up, signs in, and adds a second account. Nothing is published and
no relay is needed. The story is told in [`account`](../../modules/account/README.md).

## Run

```sh
cargo run -p fava-repl -- -c /dev/null ./examples/fava-repl/showcase/account-accounts/account-accounts.fava
```

Checked by `tools/cargow test -p fava-repl --test account accounts_script_passes`.
