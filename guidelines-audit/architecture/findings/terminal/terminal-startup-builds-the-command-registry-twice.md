# Interactive startup builds the command registry twice

**Source-confirmed.** Interactive startup constructs a registry for completion. It then calls the
same session driver used for scripts, which constructs a second registry for evaluation. Both
calls instantiate the registered binding definitions. Each registry then constructs the full
definition list again to add methods and widgets that a smaller test mount may leave out. The
ordinary terminal mount is already the full list. The registry already has shared ownership
at each call site.
[Completion startup](../../../../examples/fava-repl/src/app.rs#L158-L187) ·
[Evaluation startup](../../../../examples/fava-repl/src/run.rs#L125-L145) ·
[Registry construction](../../../../examples/fava-repl/src/module.rs#L290-L328) ·
[Registered modules](../../../../examples/fava-repl/modules/mod.rs#L70-L104)

**Advice.** Build the full definition list once and choose mounted versus generally available
entries from it. Hand the same registry to evaluation and completion. Keep the test entry point
able to supply its own definitions. The current duplication is startup work. This review did
not find a visible divergence or measure its cost.
