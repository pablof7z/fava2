# nip19-decode

Decoding text from outside: the NIP-19 published `nprofile` and `npub`, a deprecated `nrelay`, and
text that is not NIP-19. No relay is needed. The story is told in
[`nip19`](../../modules/nip19/README.md).

## Run

```sh
cargo run -p fava-repl -- -c /dev/null ./examples/fava-repl/showcase/nip19-decode/nip19-decode.fava
```

Checked by `tools/cargow test -p fava-repl --test nip19 published_text_decodes_and_bad_text_fails`.
