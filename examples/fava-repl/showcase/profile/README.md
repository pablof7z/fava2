# Edit a profile

This showcase opts into `/profile` and uses one relay for profile reads and publication.

```sh
tools/fava-repl -c /dev/null --var relay=ws://127.0.0.1:7000 examples/fava-repl/showcase/profile/profile.fava
```

`/profile` opens Name and Bio. Move between fields with Up/Down or Tab/Shift+Tab,
publish changes with Enter, or cancel with Esc or Ctrl-C. To edit without the form, use
`/profile name="My Name" about="My bio"`. Fields you omit keep their existing values.
The publication widget shows the relay's result.

The showcase generates a signer unless an init script supplies `$profile_signer`.
Other showcases can register the same command with `run!("profile/register")` and use
their own signed-in account and relay routing.
