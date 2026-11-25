# Validate the proposed workflow

Once implemented, start the normal `tools/fava-repl` launcher with a showcase that registers
`run!("profile/register")`, a test signer, and an isolated relay configured as a profile destination.
Use a second client with an empty cache for readback.

1. Seed a kind-0 event with a name, a bio, an unrelated custom field, and a tag. Check that
   `/help` shows `/profile` only in the showcase that opts in.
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
