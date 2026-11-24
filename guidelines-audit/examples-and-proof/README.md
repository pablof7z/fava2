# Examples, packaging, and proof

Examples show what app builders can do with fava2. Build tools turn the library into something an
app can use. Checks establish what was exercised at a particular revision. This section follows
those three steps, including the terminal, the iPhone examples, and the independent Swift relay
experiment.

## What an app sees

- [The group app can label a stopped post as refusal](group-app-guesses-the-relays-answer.md)
- [The terminal can show a success mark when no relay was asked](terminal-credits-empty-delivery.md)
- [The terminal repeats subscription settings it does not own](terminal-repeats-subscription-settings.md)
- [The terminal checks a paused input flag by the clock](terminal-polls-for-input.md)
- [The main terminal example uses a removed operation](terminal-guide-teaches-an-old-operation.md)

## What the build produces

- [A Swift package rebuild can discard the last usable package](swift-package-is-replaced-before-it-is-ready.md)
- [The Swift guide and the main check list disagree](swift-checks-have-two-owners.md)
- [The formatting and code checks are failing](documented-quality-checks-fail.md)

## What the runs prove

- [The phone scroll checks are incomplete](phone-scroll-proof-is-incomplete.md)
- [Opening a group showed a wait in passing simulator tests](group-open-reports-a-thread-wait.md)
- [The group examples prove different things](group-examples-prove-different-behavior.md)
- [The two-language relay experiment checks one small part](native-relay-proof-is-narrow.md)

Start with the group app's publication result and the package replacement failure for direct
effects on callers. Use the run-specific pages when a project decision depends on how much
evidence the examples provide.
