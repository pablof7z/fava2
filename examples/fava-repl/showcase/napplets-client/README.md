# Napplets terminal client

An interactive terminal NIP-5D napplet explorer built on `fava-repl` slash commands, live widgets,
`fava-napplets`, `fava-nip19`, and `fava-blossom`. At startup it launches one disposable local
Nostr relay and one disposable local Blossom server (both cleaned up automatically on exit),
publishes three sample NIP-5D manifests (`35129` named, `15129` root, `5129` snapshot with `a`/`A`
lineage) with real `/index.html` blobs on Blossom, and mounts `$catalog_widget` on the status bar.

Run it from the repository root:

```sh
tools/fava-repl examples/fava-repl/showcase/napplets-client/napplets-client.fava
```

Switch to any real Nostr relay at any time with `/relay wss://...`, or open any NIP-19 napplet link
with relay hints via `/open naddr1…` / `/open nevent1…`.

## Commands

Run `/help` at the prompt for the full list:

- `/relay <url>` — switch the active relay and restart live napplet discovery.
- `/open <target>` — open a napplet by `naddr1…`, `nevent1…`, `note1…`, `npub1…`, `nprofile1…`, or
  coordinate (`15129:<hex>:`, `35129:<hex>:<d>`), mounting a live status-bar widget and showing its
  colored card.
- `/by <author>` — discover living NIP-5D manifests (`15129` + `35129`) published by an author
  (hex, `npub1…`, `nprofile1…`, or `$me`).
- `/find <archetype>` — discover living napplets declaring a `z` archetype tag (for example
  `/find notes`).
- `/list` — show the current catalog as a colored table with shell compatibility badges.
- `/inspect` — show all NIP-5D fields of the currently opened napplet.
- `/check` — check the opened napplet's `R`/`O` capabilities, exposed domains, and NAP-INTENT
  handler eligibility against `$shell_caps`.
- `/caps` — show the simulated shell's available NAP capability domains (`$shell_caps`).
- `/caps-set <domains|none>` — update simulated shell capabilities (comma-separated, for example
  `/caps-set relay,signer,intent`, or `/caps-set none`).
- `/fetch <dest-path>` — download and SHA-256-verify the opened napplet's `/index.html` artifact to
  disk via `fava-blossom` (manifest `server` hints with automatic fallback to author kind `10063`).
