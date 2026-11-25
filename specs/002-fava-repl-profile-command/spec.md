# Feature brief: Reusable profile command in fava-repl

**Status**: Approved for implementation

## Requested

Pablo asked where commands useful to multiple showcases should live and offered a profile editor
as the first example:

> I'm thinking of a `/profile` command that publishes a kind:0 for example

> ideally with the possibility to use up/down to navigate, or tab/shift+tab through the fields and hitting enter to publish it

He showed `/profile` opening Name and Bio inputs, and `/profile name=my-name some-field=some-value`
publishing immediately. This is the current Codex conversation. The example is an input to
planning.

Pablo later asked for shared registration across showcases:

> let's make the /profile command registered as part of the preset that all the showcases use so /profile is available throughout

## Outcomes

- Every interactive showcase uses the shared profile command. The normal prompt's `/help` lists it.
- The command can edit a profile in one form with keyboard navigation or submit explicit
  fields without opening the form. Both paths use the current account and the same kind-0
  publishing operation.
- A partial edit preserves unrelated fields and tags. The terminal reports cancellation,
  publication status and errors in terms the operator can act on.

In the NIP-29 showcase, `/connect` selects the profile relay. Group operations keep their own
explicit relay scope.
