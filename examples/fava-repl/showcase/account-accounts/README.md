# account-accounts

A new user gets a key, backs it up, signs in, and adds a second account. Nothing is published and
no relay is needed. The module that gives the REPL the signer, with the Rust an app writes, is
[`fava_signer_local`](../../modules/fava_signer_local/README.md).

## How it works

A `LocalSigner` is a private key held in memory. Its `nsec` backup is the NIP-19 text of the key
bytes, so decoding it gives back the same key and the same public key. `Fava` holds one session at
a time, a signer or a bare public key: with none, `sign` fails with `NoSigner`; `log_in` replaces
the session and `current_pubkey()` follows it. `Fava` keeps no list of sessions, so the second
account is a second signer the script holds and logs in.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/account-accounts/account-accounts.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_signer_local_scripts --test_arg=accounts_script_passes`.
