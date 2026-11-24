# Idea Research: Client-defined commands in fava-repl

- **Slug**: fava-repl-client-commands
- **Created**: 2026-11-24
- **Evidence confidence (overall)**: medium. Current dispatch and scripting behavior are well supported by source. The evidence for demand beyond Pablo's request and for the whole chat workflow is limited.
- **Source snapshot**: `c64ee034`. The headless and terminal probes used an existing binary built on November 20. Group runtime evidence comes from recorded runs.

## Users & Demand

- **High, cited.** Pablo asked whether he could author a small interactive client in `fava-repl`. The NIP-29 example illustrates the desired experience with client commands, a saved public key, a contextual prompt, conversation as messages arrive, and a return to the normal REPL. This is direct stated demand from one person. [Intake](intake.md#idea-as-captured)
- **High, cited.** Earlier requests include concrete examples of creating a group and inviting a user, and a desire to compose reusable command files with `run!`. The recorded `run!` decision accepts shared scope for that use. [Group client requests](../../../docs/specs/e2e-apps.md#L146-L191), [command-file decision](../../../docs/specs/e2e-apps.md#L1103-L1135)

## Prior Art

- **High, cited.** A `.fava` author can write `invite.fava` in the configuration directory's `commands/` folder and invoke it as `run!("invite", $alice)`. It shares the caller's variables and receives typed positional arguments such as `$1`. User command files take precedence over bundled command files of the same name. A headless probe with a temporary `demo.fava` confirmed that `run!("demo", $alice)` received and returned the value, and that `/demo $alice` exited with an unknown terminal instruction. [Command lookup](../../../examples/fava-repl/src/commands.rs#L10-L34), [argument and scope handling](../../../examples/fava-repl/src/engine.rs#L1432-L1481), [existing command-file test](../../../examples/fava-repl/tests/commands.rs#L5)
- **High, cited.** In a terminal probe, a startup file bound `$alice` and returned to `fava>`. `run!("demo", $alice)` printed `"alice"`, `/demo $alice` was rejected, and `hello group` produced an evaluator error. The probe used local files and made no relay connection. [Startup and input handling](../../../examples/fava-repl/src/run.rs#L77-L90), [startup file execution](../../../examples/fava-repl/src/run.rs#L147-L170), [unknown slash instruction test](../../../examples/fava-repl/src/app.rs#L1871-L1892)
- **High, cited.** WeeChat scripts can register commands with callbacks and argument completion. They can also create a chat buffer that displays messages and sends submitted text and close events to script callbacks. Its guide shows a separate buffer. [Command hooks](https://github.com/weechat/weechat/blob/28a13b9794bbf01062eb74ad7fc2c3c1a7ec4e93/doc/en/weechat_scripting.en.adoc#L705-L732), [script buffers](https://github.com/weechat/weechat/blob/28a13b9794bbf01062eb74ad7fc2c3c1a7ec4e93/doc/en/weechat_scripting.en.adoc#L636-L666)
- **High, cited.** CPython's `cmd.Cmd` reads the current prompt on each iteration, dispatches recognized names to `do_*` methods and passes unrecognized lines to an overridable `default` method. Its synchronous loop and whitespace stripping cover narrower behavior than asynchronous chat with an editable draft. [Prompt loop](https://github.com/python/cpython/blob/v3.13.0/Lib/cmd.py#L127-L147), [input dispatch](https://github.com/python/cpython/blob/v3.13.0/Lib/cmd.py#L185-L243)

## Market & Context

- **High, cited.** The current terminal workflow combines reusable `run!` commands, live cards and ordinary REPL input. The followed-groups showcase already opens a group list and feed. Its recorded run shows the feed making newer events available through `n`. [Showcase script](../../../examples/fava-repl/showcase/simple-groups-followed/simple-groups-followed.fava#L9-L12), [recorded run](../../../examples/fava-repl/showcase/simple-groups-followed/RUN.md#L110-L127)
- **High, cited.** A separate `fava-groups` SwiftUI client has a recorded Croissant relay run with open join, member posting, a rejected outsider post and live exchange with independent `nak`. The relay guide also shows creating a group and adding a member with `nak`. These are existing ways to exercise group behavior. [Recorded simulator run](../../../docs/measurements/nip29-iphone-proof.md#L24-L40), [relay guide](../../../examples/fava-groups/relay/README.md#L26-L37)

## Data & Constraints

| Intake example | Evidence in the current checkout | Quality |
| --- | --- | --- |
| `/connect [my-relay]` and `/list-groups` | The bundled `relay` command selects a URL. An active scoped read opens the connection. `simple_groups_on($fava, $relay).start()` exposes group metadata returned by the relay. [Relay command](../../../examples/fava-repl/commands/README.md#L28-L39), [connection lifecycle](../../../examples/fava-repl/modules/fava_relay/README.md#L14-L25), [group query](../../../examples/fava-repl/modules/fava_simple_groups/README.md#L67-L83) | High, cited |
| `/create my-group` and `/join some-other-group` | The bindings expose create and join request drafts that a script can publish to the group's relay. The create operation uses the group ID. A metadata edit can set the display name. [Group API](../../../crates/fava-simple-groups/src/lib.rs#L128-L177), [management showcase](../../../examples/fava-repl/showcase/simple-groups-management/simple-groups-management.fava#L30-L56) | High, cited |
| `$alice` and `/invite $alice` | A variable can hold the public key. `put_user` accepts a key and roles for membership assignment. `create_invite` creates a code request and accepts a code string. The example leaves open which user-facing action “invite” means. [Key conversion](../../../examples/fava-repl/src/convert.rs#L33-L45), [group API](../../../crates/fava-simple-groups/src/lib.rs#L99-L108), [management bindings](../../../examples/fava-repl/modules/fava_simple_groups/management.rs#L59-L86) | High, cited |
| `/chat` and `/chat stop` | A group-scoped subscription, kind-9 publication, readback through an independent reader, and subscription shutdown are exercised by the content showcase. The normal prompt still sends leading `/` to a fixed terminal dispatcher and other lines to the evaluator. Scripts can ask for one answer with `input!` and put reactive values in cards. The prompt and its input routing belong to the REPL. [Content showcase](../../../examples/fava-repl/showcase/simple-groups-content/simple-groups-content.fava#L32-L62), [line dispatch](../../../examples/fava-repl/src/run.rs#L77-L90), [prompt](../../../examples/fava-repl/src/engine.rs#L1031-L1044), [terminal instructions](../../../examples/fava-repl/src/engine.rs#L1297-L1333), [one-answer input](../../../examples/fava-repl/src/engine.rs#L589-L645), [live card behavior](../../../docs/specs/e2e-apps.md#L2792-L2808) | High, cited |

- **High, cited.** NIP-29 policy enforcement falls outside the ordinary management showcase's fixture relay. The dedicated Croissant run covers open-group behavior and leaves invite-only admission and private reads unexercised. [Management showcase scope](../../../examples/fava-repl/showcase/simple-groups-management/README.md#L13-L17), [Croissant run limits](../../../docs/measurements/nip29-iphone-proof.md#L72-L77)

## Evidence Against the Idea

- **High, cited.** Pablo previously asked for commands to retain their meaning across apps and explicitly used `/event` as the example. The current spec reserves slash lines for terminal instructions. Allowing clients to redefine existing names would conflict with that direction. [User ruling and A67](../../../docs/specs/e2e-apps.md#L2245-L2261)
- **Medium, cited inference.** Named scripts and live cards already support part of the requested experience. For discovery and administrative actions, the demonstrated gap is how users invoke them. The chat example adds distinct behavior around the prompt and ordinary typed lines. The benefit of custom slash commands alone remains unmeasured. [Command-file contract](../../../docs/specs/e2e-apps.md#L1479-L1520), [live group showcase](../../../examples/fava-repl/showcase/simple-groups-followed/README.md), [intake](intake.md)

## Gaps & Open Questions

- [NEEDS CLARIFICATION: Who besides Pablo needs to author interactive clients in fava-repl, and how often do they hit the current limits? No broader usage or adoption estimate was established.]
- [NEEDS CLARIFICATION: Is NIP-29 the first client to try, or an illustration for a capability judged on several clients?]
- [NEEDS CLARIFICATION: Which command names should be common across clients, and what should happen when a loaded client uses a name that is already in use?]
- [NEEDS CLARIFICATION: Does “invite” mean assigning membership, creating and delivering an invite code, or another user-visible action?]
- [NEEDS CLARIFICATION: What should stay available during chat, and how should incoming messages interact with an unsent line, history and completion? The terminal probe exercised local input and dispatch.]

## Sources

- Repository snapshot `c64ee034` and the [intake](intake.md). Individual source and recorded-run links appear beside the findings.
- [WeeChat scripting guide](https://github.com/weechat/weechat/blob/28a13b9794bbf01062eb74ad7fc2c3c1a7ec4e93/doc/en/weechat_scripting.en.adoc) (host: `github.com`, policy: allowlisted).
- [CPython `cmd` source](https://github.com/python/cpython/blob/v3.13.0/Lib/cmd.py) (host: `github.com`, policy: allowlisted).
