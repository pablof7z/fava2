# Blossom terminal client

An interactive terminal Blossom media client built on `fava-repl` slash commands and live widgets.
At startup it launches one disposable local Nostr relay and one disposable local Blossom server
(both cleaned up automatically on exit), logs in, publishes your initial kind `10063` server list,
and mounts `$servers = $fava.blossom_servers($me).start().live()` on the status bar.

Run it from the repository root:

```sh
tools/fava-repl examples/fava-repl/showcase/blossom-client/blossom-client.fava
```

## Commands

Run `/help` at the prompt for the full list:

- `/server <url>` — switch the active Blossom server for uploads and listing.
- `/servers` — show the active server and your kind `10063` server list.
- `/server-add <url>` — add a server URL to your kind `10063` server list and publish.
- `/server-remove <url>` — remove a server URL from your kind `10063` server list and publish.
- `/upload <file-path> [content-type]` — stream a local file to the active Blossom server and print
  its colored blob card.
- `/blobs [pubkey]` — list blobs on the active server as a colored card.
- `/download <url-or-sha256> <dest-path> [author]` — stream a verified download to disk with
  automatic kind `10063` fallback.
- `/delete <sha256>` — delete a blob by digest from the active server.
