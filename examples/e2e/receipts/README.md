# Receipts: settlement, durability, restart

The app publishes one event, then waits until every destination relay has actually
acknowledged it — not merely "stopped moving". Then the process is SIGKILLed. On restart
the app looks the write up by its receipt id, finds the same receipt, and nothing is
republished on the wire.

## The API

```rust
let write = fava.publish(builder)?;

// publish returned on durable acceptance, not on delivery
write.receipt()?.outcome == ReceiptOutcome::Open

// every destination acknowledged; ack=0/rejected=2 does NOT pass
let receipt = write.settled(all_acknowledged()).await?;

// every destination reached some terminal fact, whatever it was
let receipt = write.settled(all_terminal()).await?;

// after a restart: the same id, the same receipt, no re-publish
fava.receipt(receipt_id)

// broadcast<(ReceiptId, Option<Receipt>)> — filter for your own id
fava.receipt_changes()
```

## Why it looks like this

The two predicates are one instruction of his: "add an unmistakable `all_acknowledged`
(or rename `fava::all()` -> `all_terminal`) so `Complete` can't masquerade as success when
`acknowledged=0, rejected=2`" (28992). `all()` is dead; nothing here uses it.

The restart is a gate he wrote, not a feature an agent proposed: "SIGKILL + restart recovers
the same `WriteId`/`ReceiptId` with NO duplicate `EVENT` re-publish" (29524). That is what
makes the receipt the thing you wait on rather than a handle you hold.

He asked what the receipt is and how the waiting works — "what's fava.receipt?" (52403),
"is receipt canges done as tokio signals" (52427) — and took the answer: a `broadcast`,
because two receipts share one channel and coalescing would drop one write's news for
another's; the store is the truth and the channel is only the prompt.

`ReceiptOutcome::Open` appears in a sketch written for him at 40355, after he asked
"use an example to illustrate the issue" (40338); the point it illustrates is his — a
parked write is durable and its identity outlives the process.

Nothing here versions a schema. "I said no more schema versions -- it's all version 1
until any of this crap is usable!" (48575).

The directory runs under his runner: it "simply receives ordinary repl command lines and
executes sequentially without a pty; any omitted promptable input fails, proving the script
broken" (34407).

## Open

- **How a Fava is opened on a durable store is unnamed.** `Fava::open(dir)` in `main.rs`
  is a placeholder. The only "reopens the store" phrasing in the dump is an assistant's
  (40358); his statement is the recovery gate (29524), not a constructor.
- **`Receipt`'s fields are unsettled.** Only `outcome` reaches him in a sketch (40355).
  `acknowledged` / `desired_destinations` come from an agent describing the old REPL's JSON
  output (33779). He never named them.
- **Whether a `ReceiptId` is persistable/parseable by an app.** `main.rs` writes it to a
  file and parses it back on restart. His gate says the id *recovers*; it does not say the
  app may hold it as text.
- **No bound on `settled()`.** The old REPL capped it at 10 s (33710, agent-origin) and an
  audit warned a hung signer stalls `write.settled()` forever (22357, agent). No statement
  of his exists either way. He did rule against timers on a parked publish (48007).
- **Cancellation.** `CancelWrite` appears only inside vocabulary-audit lists he pasted for
  an agent to rule on (15662, 17105). No utterance of his wants it. Not built.
- **`fava.open_receipts()`, `fava.diagnostics()`, `fava.preview_routes()`** appear only in
  agent surveys of the old REPL (33744, 33684, 33742) with no comment from him. Deliberately
  absent here.
