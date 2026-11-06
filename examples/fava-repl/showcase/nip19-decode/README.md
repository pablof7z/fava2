# nip19-decode

Decoding text from outside: the NIP-19 published `nprofile` and `npub`, a deprecated `nrelay`, and
text that is not NIP-19. No relay is needed. The module is
[`fava_nip19`](../../modules/fava_nip19/README.md).

## How it works

NIP-19 text is Bech32: a prefix (`npub`, `nprofile`, `nevent`, `naddr`, `nrelay`, ...), the data and
a checksum. `npub`, `nsec` and `note` carry 32 bytes; `nprofile`, `nevent`, `naddr` and `nrelay`
carry typed fields (key, relay hints, author, kind, identifier). `decode` checks the checksum and
the prefix, and returns a `Nip19` value with real keys and ids, not strings. Text with a bad
checksum or a prefix NIP-19 does not define fails with a message the app can show.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/nip19-decode/nip19-decode.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_nip19_scripts --test_arg=published_text_decodes_and_bad_text_fails`.
