# Proposed authoring and terminal contract

Register the shared bundle in a startup showcase:

```fava
run!("profile/register")
```

The bundle is the single declaration site. Proposed registration shape:

```fava
command!("profile", "edit.fava", { description: "Edit and publish your profile", arguments: "fields" })
```

The REPL recognizes this argument mode only on the declared alias. Existing aliases using
positional arguments still accept ordinary text and typed variables.

## Interactive

`/profile` opens a form for the signed-in account. Name and Bio show current values. Name receives
initial focus. Up and Down and Tab and Shift+Tab move between the fields. Normal cursor and text
editing work inside a field. Enter submits the changed fields for publication. Esc or Ctrl-C cancels
and returns to the normal prompt. Bio edits the `about` key. Other fields remain intact.

## Inline

```text
/profile name="My Name" about="My bio" some-field=some-value
```

Split each argument at its first equals sign. Quoted values can contain spaces, and additional
equals signs belong to the value. Keys are nonempty and contain neither spaces nor equals signs.
Values are strings, including an explicit quoted empty string. Custom keys are accepted.
Duplicate keys and malformed arguments produce usage feedback before any publication. With fields
supplied, the command resolves and patches the same base and starts publication without a form.

Both routes use one existing publication. The terminal reports a missing account, unavailable base
or destination, signing failure, and relay refusal through the relevant existing owners. A
successful relay acknowledgment is reported separately from starting the publication.
