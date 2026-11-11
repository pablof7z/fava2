# Presentation cards

`PresentationWidget` is the REPL's styled text card. The first line is a heading; the card adds
background, padding and wrapping. Its parts use the same text and colors as `print!`.

An unassigned value prints one snapshot in the transcript, before the next statements:

```text
PresentationWidget::new("Watch the traffic\n", "Look for ", {text: "REQ → EVENT → EOSE → CLOSE", color: "cyan"}) // output=true
$a = 1
$b = 2
```

It creates no status-bar chip or follower. Script output is selected for that one statement
by `// output=true`, as for every other value.

Assign the value for a retained card, and use explicit references for the parts that follow a binding:

```text
$a = 1
$demo = PresentationWidget::new("Current value\n", "a = ", {text: ref!($a), color: "cyan"}) // output=true
/expand $demo
$a = 2
```

The same expanded card now shows `a = 2`. `/collapse $demo` leaves its chip on the bar;
`/hide $demo` removes it. Static cards remain available through these controls too.

Regular parts capture their values immediately. `ref!($a)` follows the variable, and
`ref!($item.field)` follows that path through later rebindings and native live changes. A
reference accepts a variable path; calls and arbitrary expressions are errors. Literal parts
are strings; styled text values and referenced targets also accept numbers, booleans, null and
public keys. An unavailable referenced path appears
as an ordinary error in the card and can recover when the binding is available again.

The [close-on-EOSE showcase](../../showcase/subscriptions-close-on-eose/README.md) uses an inline
introduction followed by one retained guide. Its phase, step and Alice's live event count
update while the traffic cards show the actual relay frames.
