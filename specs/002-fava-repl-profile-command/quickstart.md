# Validate the proposed workflow

The [profile showcase](../../examples/fava-repl/showcase/profile/README.md) uses the normal
`tools/fava-repl` launcher with a signed-in account and a selected relay. The Bazel target
`//examples/fava-repl:profile_terminal` exercises it with an isolated relay and an independent
client for readback.

1. Seed a kind-0 event with a name, a bio, an unrelated custom field, and a tag. Check that
   `/help` shows `/profile` through the shared terminal preset.
2. Open `/profile`. Verify both initial values and both navigation key pairs. Edit Bio and submit.
   Confirm relay acceptance and verify independently that the new event preserves the other fields
   and tag.
3. Run `/profile name="New Name" some-field=changed`. Observe the ordinary publication status with
   no form. Independently verify both changes and the preserved bio.
4. Cancel a draft, run a malformed inline command, and provoke a read or publish failure in the
   isolated fixture. Confirm that cancellation and bad input send no replacement, that a read
   failure cannot become an empty profile, and that publication refusal is shown accurately.
5. Run the `fava-repl` tests with Bazel. Extend the existing terminal harness for navigation,
   cancellation, and independent relay readback. [Terminal test precedent](../../examples/fava-repl/tests/simple-groups-chat.py)

## Verified

The normal launcher edited a seeded profile by keyboard and inline fields. An independent relay
read verified the signed kind-0 event and the untouched fields and tag. The terminal proof also
covered a completed empty read, a refused read, cancellation, and unchanged submission.
Using the publication-progress fixture, one relay accepted the edit and the other refused it.
The terminal showed partial delivery and the relay's refusal reason, and an independent read
confirmed the accepted update.
