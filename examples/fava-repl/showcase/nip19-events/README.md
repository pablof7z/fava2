# nip19-events

Bob shares links to his profile, a note and an article: each is the NIP-19 text it should be and
decodes back to the fields it came from. No relay is needed. The module is
[`fava_nip19`](../../modules/fava_nip19/README.md).

## How it works

`Nip19::encode_pubkey` gives an `npub` for a key and an `nprofile` when relay hints are given.
`Nip19::encode_event` chooses by the event's kind: an addressable kind (30000 to 39999) becomes an
`naddr` naming the author, kind and first `d` tag, so the link survives edits; every other kind
becomes an `nevent` with the id, author, kind and hints. Relay hints keep their order and spelling.
The script decodes each result and compares the fields with the ones it started from.

## Run

```sh
tools/bazelw run //examples/fava-repl:fava-repl -- -c /dev/null "$PWD/examples/fava-repl/showcase/nip19-events/nip19-events.fava"
```

Checked by `tools/bazelw test //examples/fava-repl:fava_nip19_scripts --test_arg=events_encode_to_the_references_they_should`.
