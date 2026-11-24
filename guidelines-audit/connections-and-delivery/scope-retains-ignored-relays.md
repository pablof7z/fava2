# A scope can retain a relay list it says it cleared

**Confirmed lower-level representation problem.** Exclusive relays are the complete set for an
operation. The user's decision says they clear the extra relays. The normal `fava` read and
publish builders resolve those settings so exclusivity always wins. A lower-level
`fava-scope` caller can set exclusive relays and then add extra relays back to the same scope.
The scope reports those extra relays and compares them in equality, though it never uses them.

For example, two scopes both work only with relay A. Add relay B to the extra list of one scope
after choosing A. The two scopes compare differently even though both will do the same relay
work. No caller-visible routing mistake in the ordinary `fava` builders was found.
[Human decision](../../docs/specs/scope.md#L792)
[Scope setters and equality](../../crates/fava-scope/src/lib.rs#L132)
[Builder resolution](../../crates/fava/src/lib.rs#L81)

## Advice

Make the scope own the complete relay selection with no ignored list beside it. Let the ordinary
builders pass it their settings once and preserve the agreed precedence. Constitution II and IV
favor a resolved operation whose fields describe what it can actually do.
