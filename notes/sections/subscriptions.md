## How many asks become how many REQs

An app opens as many queries as it likes. What reaches a relay is fewer.

Two things decide it, and which one applies depends on whether the demand arrived before or
after a subscription was already sent.

**Before it is sent, demand is batched.** There is a short window. Everything that arrives
inside it is compiled together and leaves as one REQ.

```
two observations both want kind 1 from alice, on relay1, at about the same time
    -> both land inside the window
    -> one REQ goes out
    -> both observations are served by it
```

The window is anchored to the first arrival and does not extend when more demand arrives. A
window that slid forward on every arrival would never close under a steady stream.

**After it is sent, demand attaches or opens alongside.** New demand that the live subscription
already covers attaches to it and sends nothing. Demand it does not cover opens its own REQ next
to it.

```
kind 1 from alice is live on relay1, and another observation asks for kind 1 from alice
    -> nothing goes out
    -> it attaches to what is already open

kind 1 from alice is live on relay1, and an observation asks for kind 1 from bob
    -> the live subscription is left exactly as it is
    -> a second REQ opens beside it
```

**A live subscription is never rewritten.** Widening one means the relay re-serves the window it
already served, and that cost grows with every widening. Closing and reopening as
`authors:[alice, bob]` is not done.

**A subscription closes when its last owner is gone, and for no other reason.** Dropping one
observation never disturbs another. A subscription whose remaining owners want less than it
carries is kept as it is rather than narrowed.

```
two observations share one REQ, and one of them is dropped
    -> the REQ stays open, unchanged
    -> the other observation notices nothing

the last observation on a REQ is dropped
    -> CLOSE goes out
```

Whether a live subscription covers some new demand is one question with one answer. Whoever owns
the subscription and whoever plans the next one read the same answer. Two answers there would
under-fetch silently — an observation attached to something that does not actually cover it,
receiving less than it asked for and never knowing.

```rust
let a = fava.observe(Query().kinds([1]).authors([alice]));
let b = fava.observe(Query().kinds([1]).authors([alice]));  // no new REQ
let c = fava.observe(Query().kinds([1]).authors([bob]));    // a second REQ

drop(a);  // b keeps receiving; nothing is sent
```

### What this assumes

- Relays charge for re-serving a window that was already served, so widening a live subscription
  is more expensive than opening a second one.
- Demand arrives in bursts — an app opening a screen asks for several things at once.
- An app does not know or care how many REQs its queries became.

### What this requires

- Demand arriving close together on one relay leaves as one REQ.
- The batching window is anchored to the first arrival and never extended by later ones.
- Demand arriving after a subscription is live attaches to it when it is covered, and opens
  alongside when it is not.
- A live subscription is never rewritten, narrowed, or reopened to accommodate new demand.
- A subscription closes only when nothing owns it. Dropping one observation never affects
  another sharing the same REQ.
- Whether a subscription covers some demand has exactly one answer, read by everything that
  needs it.

### Still open

- What each observation sees of events arriving on a REQ it shares but did not itself ask for.
  Raised at fava:42892 — "if a subscription on relay1 was created with id sub1, shouldn't
  whatever receives subscriptions' events receive the payloads it cares about?" — in a thread
  where a publisher sharing a session had its own OK dropped behind unrelated EVENT frames.
- The length of the batching window, which is a policy number rather than a rule.

<!-- evidence
fava:45050 — his statement of both rules: "if the first subscription hasn't executed yet (since
  there's a debounce for it), and the second REQ comes in, they should execute as one … and, of
  course, if another subscrtipion like kinds:[1],authors:[1] comes in after any of them has
  executed already and its open we don't create another subscription."
fava:45075 — the window: fixed, first-arrival-anchored, "a sliding deadline starves under a
  steady arrival stream"; demand inside it "is compiled as one cohort and becomes one REQ";
  after the freeze demand "either attaches to an incumbent that already physically covers it, or
  opens its own request alongside it", with owner and planner reading the same predicate
  "because two answers there would be silent under-fetch".
fava:45075 — never rewriting: "Rewriting a running subscription costs the relay a full re-serve
  of the window it already served, and the cost is quadratic in the number of growth steps. It
  is never taken." And in his example, "nothing closes. A second subscription opens alongside."
fava:45075 — closing: "Every running subscription whose last logical owner is gone. There is no
  other reason to close one. A subscription that keeps an owner is retained unchanged, even when
  it is now broader than what its remaining owners asked for."
fava:42892, fava:43445 — the fan-out question, still open.
fava:35429 — "Deduplication: identical needs coalesce to one observation/REQ".
Numbers deliberately omitted: the window was 10ms against his guess of 16ms, a policy value
  rather than part of the rule.
-->
