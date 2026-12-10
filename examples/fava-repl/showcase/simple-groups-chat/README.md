# Simple groups chat

Run from the repository root in a terminal.

```sh
tools/fava-repl -c /dev/null examples/fava-repl/showcase/simple-groups-chat/simple-groups-chat.fava
```

Open a second terminal for another participant. Each launch generates a fresh signer. To use an
existing identity, pass your own REPL init file with `-c` and bind `$chat_signer` to a
`LocalSigner` there. The client signs in as that signer. Use a NIP-29 relay that permits the
group operations you intend to perform.

```text
/help
/connect ws://127.0.0.1:9888
/create my-group
/list-groups
$alice = "<Alice's public key>"
/invite $alice
/info my-group
/chat my-group
my-group> Hello
my-group> /chat stop
```

`/create` and `/join` select the group after the relay accepts the request. In another
session, `/connect` to the same relay, then `/join my-group` on an open group. An optional
second argument supplies an invite code for a relay that requires one. In this example
`/invite $alice` asks the relay to add Alice directly as a member.

`/list-groups` shows the names, IDs, and access status of the groups discovered so far.
`/chat [channel]` opens the transcript and `/info [channel]` shows the metadata, admins, and
members the relay provides. Both accept a group ID, a unique discovered name, or a discovered
path like `#mosaico/test-fork`. Quote names containing spaces. Omit the channel to use the one
selected by `/create`, `/join`, or the last `/chat <channel>`. Opening or inspecting an existing
channel sends no membership request. The relay decides which records and messages you can read.
`/connect` starts discovery and selects the relay for `/profile`. Use `/profile` at the
normal prompt to edit the signed-in account's profile. `/create`, `/join`, and `/invite`
report the request in progress and confirm success when the relay accepts it. If the relay refuses, the
command shows its reply. Running a command with missing arguments shows its usage.

While chatting, ordinary lines send text and incoming events appear above the input. Page Up
and Page Down browse the retained transcript. `/chat stop` returns to the same REPL session.
The last outgoing publication is available there as `$fava.publication($chat_publication)`.

The startup file registers commands through [`command!`](../../README.md). Each handler is an
ordinary script using the [group bindings](../../modules/fava_simple_groups/README.md). The
chat mode owns one group content subscription. It sends kind-9 events through that same group
handle, and the transcript renders the events observed by its subscription.
