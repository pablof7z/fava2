# fava-router-outbox keeps fava alive after the app drops it

**Confirmed ownership problem.** Installing `fava-router-outbox` makes it an owner of the library
instance that owns the router. Dropping the app's last handle cannot release that ownership loop,
even when the app has opened no reads or publications. This also keeps the router's cleanup from
running. Independent network work may still stop when its requests are dropped.

```text
fava → installed routers → fava-router-outbox
  ↑                              │
  └──────── keeps a copy ────────┘
```

`Fava::new` hands the full library handle to the router constructor. `fava-router-outbox` stores a
strong copy, and the routing owner stores the installed router strongly. Its background reader uses
a weak reference, but the loop already exists without that reader. The specification acknowledges
the loop as an existing fact. [Assembly](../../crates/fava/src/lib.rs#L212)
[Router construction](../../crates/routers/outbox/src/lib.rs#L39)
[Router cleanup](../../crates/routers/outbox/src/lib.rs#L274)
[Installed routers](../../crates/fava-routing/src/lib.rs#L482)
[fava construction notes](../../docs/specs/fava.md#L863)

## Advice

Keep relay-list reads on the ordinary subscription path. Give the installed router access to that
operation without ownership of its installer. Check that a library instance releases its owners
after its last public handle drops, including with an installed router and no work started.
Constitution II applies to who owns the lifetime of the instance as well as who chooses relays.
