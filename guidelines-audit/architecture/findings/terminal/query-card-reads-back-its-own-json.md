---
audit_concern: Responsibility
---

# The live query card reads back its own JSON projection

The query card converts typed sorted rows to script maps, then JSON, then extracts `value` and
`events` to recover display data it already had.

Read typed display rows from the started query. Keep script formatting at the terminal boundary.

[Library result and REPL conversion](../../../../examples/fava-repl/src/query.rs#L96-L145) ·
[Card projection reads JSON fields](../../../../examples/fava-repl/src/query.rs#L236-L252) ·
[Card snapshot caller](../../../../examples/fava-repl/modules/fava/value_subscription_card.rs#L34-L91)
