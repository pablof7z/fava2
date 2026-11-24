# Idea Intake: Client-defined commands in fava-repl

- **Slug**: fava-repl-client-commands
- **Created**: 2026-11-24
- **Source**: Pasted conversation about `examples/fava-repl/`
- **Type**: new-capability

## Idea (as captured)

> can a fava-repl showcase or something provide/implement its own "commands"
>
> like I would like to be able to hava a "client" built with fava-repl script or something like that that does things
>
> for example imagine if I were to build a nip29 barebones client that provides the user with commands like
>
> ```
> /connect [my-relay]
> /list-groups
> /create my-group
> /join some-other-group
> $alice = <some-pubkey>
> /invite $alice
> /chat < -- this command would start a chat such that the prompt becomes `groupid> ` and whatever I type there is sent as a chat message to the group, whenever someone else writes it shows me what was said -- kinda like a mIRC interface basically. I could do /chat stop when I want to stop that thing and I go back to the normal fava repl mode
> ```
>
> is this possible currently? if not, what would be the right way of allowing fava commands like this to exist?

## Restated

Explore whether a showcase, script, or similar program can provide its own interactive commands inside `fava-repl` so it can act as a small client. A barebones NIP-29 client illustrates the idea with group commands and a chat mode that sends typed messages, displays incoming messages as they arrive, and lets the user return to the normal REPL.

## Origin & Context

- **Raised by**: Pablo Fernández in the `fava2` workspace conversation on 2026-11-24.
- **Trigger**: Pablo described a barebones NIP-29 client as an example of the kind of interaction he wants to build with `fava-repl`.
- **Related example**: The repository has a [groups showcase](../../../examples/fava-repl/showcase/simple-groups-followed/README.md) with a live group list and feed.

## First-Glance Unknowns

- [NEEDS CLARIFICATION: Which parts of this interaction, if any, can a showcase or script already provide through `fava-repl`?]
- [NEEDS CLARIFICATION: If there is a gap, what should authoring and loading a client with its own commands look like?]
- [NEEDS CLARIFICATION: How should client commands and ordinary REPL input, including variables such as `$alice`, interact?]
- [NEEDS CLARIFICATION: Which input and output behaviors from the chat example should a client be able to control, including the prompt, incoming messages while typing, and returning to the REPL?]
