# The live query card reads back its own JSON projection

**Source-confirmed.** A started sorted query still has typed rows containing each value and its
seen-event facts. The generic script view turns those rows into maps with string keys such as
`value` and `events`. The card calls that view for every snapshot, converts each map to JSON,
then extracts the same names to build display text and counts again. The typed row count was
already available during the first conversion.
[Library result and REPL conversion](../../../../examples/fava-repl/src/query.rs#L96-L145) ·
[Card projection reads JSON fields](../../../../examples/fava-repl/src/query.rs#L236-L252) ·
[Card snapshot caller](../../../../examples/fava-repl/modules/fava/value_subscription_card.rs#L34-L91)

**Advice.** Let the type-erased started handle provide a small typed display row directly from
its native result. Keep script object formatting at the script boundary. That leaves ordering
and counts with `fava`, and removes an internal dependency on the console's output spelling.
