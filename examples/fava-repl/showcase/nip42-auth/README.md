# nip42-auth

Self-contained end-to-end walkthrough of NIP-42 relay authentication across `fava`, `fava-relay`,
`fava-relay-pools`, and the REPL's interactive `AuthPrompt` widget against disposable local
scripted relays (no external network or wrapper required).

## Run

At a terminal, the script expands the live `$pool` (`PoolCard`) and `$auth` (`AuthPromptCard`)
cards so you can watch authentication badges, multi-socket splits, and interactive decisions live,
then leaves you at the prompt with Alice signed in and the local relays still running:

```sh
tools/fava-repl examples/fava-repl/showcase/nip42-auth/nip42-auth.fava
```

Press `Option+Down` (`Alt+Down`) to focus the status bar, `Left`/`Right` to choose `$pool` or
`$auth`, `Up`/`Down` to select rows in an expanded card, and `a` / `d` / `p` on a pending
`AuthPrompt` row to approve, decline, or pass a challenge. `Ctrl-D` exits and cleans up every
spawned relay process via `hook!("on_exit", "pid_cleanup", <pid>)`.

To verify headlessly through Bazel (script test + live PTY terminal test):

```sh
tools/bazelw test //examples/fava-repl:auth_prompt_scripts //examples/fava-repl:nip42_auth_terminal
```

## What it proves

1. **Auth required before `REQ`** (`require-read`): an unauthenticated `REQ` receives `AUTH` +
   `CLOSED auth-required:`, parks until `$auth.approve(id)`, authenticates in place, replays the
   `REQ` automatically, and delivers the stored note + `EOSE`.
2. **Partial results unauthed, private events after `AUTH`** (`partial-proactive`): public notes
   and `EOSE` arrive immediately while a proactive `AUTH` pops up in `$auth`; approving replays the
   open `REQ` automatically and streams the private note into the same subscription.
3. **Auth required to publish** (`require-write`): `OK false auth-required:` parks the publication
   indefinitely while `$auth` waits. Declining ends the publication as `Refused`; after
   `$net.offline()` + `$net.online()`, retrying the same signed event and approving lands `Accepted`.
4. **Multi-account socket sharing & split on auth** (`require-write`): Alice and Bob share 1
   unauthenticated socket; Bob publishes and authenticates socket #1 in place (`Authenticated(bob)`),
   Alice's existing `REQ` continues receiving Bob's live events on socket #1, Bob's new `REQ` reuses
   socket #1, and Alice's new `REQ` opens socket #2 (`$pool` shows both sockets side by side).
5. **`AcceptUserRelays` (NIP-65 kind `10002`) auto-auth**: listing a `require-read` relay in Alice's
   kind `10002` relay list causes `AcceptUserRelays` to authenticate silently without prompting
   `$auth`.
6. **Relay-side `AUTH` rejection** (`reject-auth`): approving a challenge whose `AUTH` event the
   relay refuses with `OK false "restricted: not allowed"` transitions `Relay::authentication()` to
   `{ Rejected: "restricted: not allowed" }` and closes the parked `REQ` with that reason.
7. **Logged-out challenge (`approve_as`)**: subscribing while logged out surfaces a challenge with
   `account: null` and `has_signer: false`; plain `$auth.approve(id)` fails cleanly without dropping
   the entry, and `$auth.approve_as(id, $alice_signer)` authenticates and delivers the note.
8. **Zero kind `22242` cache leakage**: `$fava.query({ kinds: [22242] }).get()` remains empty.
