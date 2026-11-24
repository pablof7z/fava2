# The terminal repeats subscription settings it does not own

The terminal tool `fava-repl` keeps a real fava subscription description and a second copy of
four settings for display. When it receives an existing description, it fills in the display
copy with defaults. It also repeats the rule that skipping stored events turns off request
sharing and recent-check reuse. The display therefore depends on how the description reached
the terminal. A library change can leave a working subscription alongside a misleading display.
[Terminal wrapper and defaults](../../examples/fava-repl/src/collect.rs#L60)
[Repeated setting rules](../../examples/fava-repl/src/collect.rs#L142)
[Printed values](../../examples/fava-repl/src/value.rs#L338)
[Rules in fava](../../crates/fava/src/lib.rs#L773)

The group binding already wraps a subscription description returned from the library. The
inspection found the second copy and its guessed defaults. It did not establish that today's group
binding returns different values for these four settings.
[Group binding](../../examples/fava-repl/modules/fava_simple_groups/mod.rs#L119)

**Advice.** Remove settings from the display unless callers need to inspect them. If they do,
read the effective values from the library that runs the subscription. That keeps the terminal an
example of the same operation an app would use, as principles II and III require.
