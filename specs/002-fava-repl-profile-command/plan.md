# Implementation plan: Reusable /profile command for fava-repl

- **Status**: Proposed for review
- **Date**: 2026-11-25
- **Feature**: [Feature brief](spec.md)

Put the shared command in `examples/fava-repl/commands/profile/`. A showcase opts in with
`run!("profile/register")` in its startup script. The bundle owns the alias, description,
and workflow. Each showcase supplies its existing account and routing context.

## Implementation order

1. **Support opt-in bundled registration.** The REPL already embeds the commands directory.
   Extend its script source and resolved-handler types to represent either a real file or an
   embedded command key. In both cases, resolve a handler relative to its declaring source.
   An embedded sibling uses the exact bundled key after registration. Existing file-relative
   commands and the normal `run!` resolver continue to serve their respective callers.
2. **Support named fields on declared commands.** Extend `command!`'s optional description
   argument to accept an options object declaring named fields. For that alias, parse supplied
   `key=value` arguments into one patch value. Use the existing slash tokenizer and string
   escapes. Positional commands retain their grammar. [Contract](contracts/profile.md)
3. **Add a one-shot form to the existing console.** Reuse the input request, text editor, and
   wait accounting that exclude time spent waiting on a person. The screen owns layout, focus,
   editing, and cancellation. The evaluator's proposed `form!(fields, supplied)` returns an
   inline patch directly when supplied, or opens the form and returns its changed fields on
   Enter. Cancellation and an unchanged form end the handler cleanly before publication.
   Handle that result at the command boundary so the script needs no new branching
   construct. [State and data](data-model.md)
4. **Expose the profile operation.** Add the missing thin `fava-profile` binding. The profile
   owner exposes the selected profile and initial read progress together, using one underlying
   subscription. The existing live profile API projects its value from that same operation.
   Use the best known profile when available. Consult initial read progress before treating an
   empty snapshot as a first profile. Expose the route owner's discovery completion through
   the subscription if needed. Per-relay progress cannot prove that route discovery is done.
   Apply the patch through
   `Profile::set`. The REPL binding folds the patch over the typed draft. Submit the draft with
   ordinary `Fava::publish`, with the draft's author set to the key selected at entry so normal
   signer validation rejects a mismatch. [Research and alternatives](research.md)
5. **Ship the bundle and prove one workflow.** Use a small routed showcase to prove both paths
   over the same relay and signed-in account. Independently read back kind 0. Confirm that the
   existing publication view reports actual acceptance or failure. Have the script explicitly
   show the live publication widget after starting publication, without waiting on every
   destination before restoring the prompt. [Validation guide](quickstart.md)

## Technical context and constitution check

Use Rust 2024, the existing Ratatui screen and text editor, the scripted command evaluator,
`fava-profile`, and current Fava read and publish operations. The form is terminal-only.
Passing named fields requires no input request or form round trip. No new configuration,
storage, routing path, or protocol behavior is needed.

- The command bundle owns its verbs and help. The REPL owns the argument grammar, executor,
  and form. `fava-profile` owns field decoding, edits, and conversion. Fava owns account
  resolution, signing, routing, and delivery.
- One form result and one publish path serve both invocations. A profile read owns its progress
  and lifetime. The form never writes, and the command never constructs kind-0 JSON itself.
- The plan proposes sparse edits, current-account publishing, and opt-in installation. It does
  not restore the previous `new-profile` command, which generated a fresh identity. The user
  can review the new behavior before implementation.
