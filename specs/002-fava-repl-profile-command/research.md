# Research and decisions

## Where shared commands belong

**Decision.** Put shared scripts in the command bundle and activate the profile alias with
`run!("profile/register")` from a showcase's startup. Keep the registration and help in that
one file. Resolve its handler as a bundled sibling.

The bundle already embeds `commands/**/*.fava` and uses configuration-first lookup for
`run!`. `command!` scopes registration to startup, and its current relative resolver needs
a physical declaring path. Tracking an embedded source name closes that gap. A local
forwarder in every showcase duplicates activation and help. Automatic global installation
would expose publishing commands in clients that have not chosen them. The older
`new-profile` command was explicitly removed. This proposal edits the signed-in account and
requires opt-in. [Command lookup](../../examples/fava-repl/src/commands.rs),
[source context](../../examples/fava-repl/src/run.rs), [historical decision](../../docs/specs/e2e-apps.md#packaged-commands)

## Interaction

**Decision.** Use one form request beside the existing one-answer input request and opt-in named
fields on slash registrations. The existing literal chat mode has a line handler and a live
view. It does not own multi-field focus or editing. Several `input!` calls lose field navigation.
Using the typed form result for both invocations also avoids adding arbitrary control flow to the
script language. A JSON object inline would be less convenient than the requested
`name=value` syntax. [Console requests](../../examples/fava-repl/src/console.rs),
[editor](../../examples/fava-repl/src/entry.rs), [slash arguments](../../examples/fava-repl/src/syntax.rs)

## Profile replacement and result

**Decision.** Load a profile as a typed draft with the existing routed profile read, expose initial
read progress through the same operation, and apply only submitted changes. The current
`Live<Option<Profile>>` alone cannot distinguish pending from empty. An ordinary `Fava::query`
is cache-only. Creating a new draft on the first `None` would risk replacing unrelated fields.
Use a known profile immediately. For a completed empty result, require completed route discovery
and successful initial reads from the selected relays. An empty request list or a current relay at
EOSE cannot prove that outbox discovery has finished. Carry the existing route state through the
owning subscription as needed. This preserves the best-known-profile behavior.
[Route state](../../crates/fava-routing/src/lib.rs), [Profile design](../../docs/specs/profile.md),
[Profile implementation](../../crates/fava-profile/src/lib.rs),
[Fava read APIs](../../crates/fava/src/lib.rs)

Kind 0 is replaceable, and Bio is `about`. The published event carries the complete patched
profile. Use `Profile::set` and the existing draft conversion so the rest follows the library's
current preservation and encoding rules. Untouched logical fields are preserved even when their
representations are normalized at conversion. Pin the author and the best known base when opening
the edit. Set the draft's author so the existing publish builder rejects a different signer.
Follow the existing profile contract for concurrent changes. The command edits
that base and publishes a replacement through the ordinary operation.
Report delivery through the existing publication state, distinguishing signing, refusal and
acceptance. Use the current showcase's normal profile routes, including any app and outbox
routers it chose. Do not infer profile routes from a selected NIP-29 group.
[NIP-01](https://github.com/nostr-protocol/nips/blob/master/01.md#kinds),
[NIP-24](https://github.com/nostr-protocol/nips/blob/master/24.md),
[profile draft](../../crates/fava-profile/README.md),
[publication binding](../../examples/fava-repl/modules/fava_publications/mod.rs)
