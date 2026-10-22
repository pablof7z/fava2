# Documentation

How fava2's product documentation is organized. What the user asked for is kept separately, in
the ledger described in [Requirements](requirements.md).

## Layout

- `docs/specs/README.md` indexes the specs.
- Each `docs/specs/<area>.md` specifies one area of the product, such as the relays in `relays.md`.
- `docs/specs/misc.md` holds the user's demands that fit no area, such as how agents work with the
  user, and one-off requests, so nothing is lost for lack of an area file.
- `docs/specs/meta/` describes the documentation itself.

## Structure of a spec

Each `docs/specs/<area>.md` has these sections, in this order:

1. **Requested.** The user's words that bear on this area, quoted verbatim, in time order, each
   followed by its time in UTC and its source: ``YYYY-MM-DD HH:MM, <Harness> session `<id>` ``.
   Shorten a quote only with `…`; never paraphrase it.
   - **Changes of direction.** When the user changed their mind, quote both statements, and say
     after the later one that it changes the earlier.
   - **Adjacent demands.** Quote every demand that affects this area, not only those mainly about
     it, and say how it applies here.
   - **Reactions.** When the user's words answer an agent, say what the agent proposed or asked,
     rephrased: "An agent suggested …; the user agreed." A bare "yes" or "go" means nothing
     without that context.
   - **Unsourced**, an optional subsection: ledger entries for this area whose original words
     cannot be found, listed until the user confirms them or they move to Assumptions.
2. **Assumptions.** Every decision the design makes that the Requested section does not state,
   such as file formats, locations, defaults, and edge-case behavior, numbered A1, A2, …. Each is
   stated plainly enough that a contradiction with the user's words is visible.
3. **Design.** The whole current design of the area: requirements and assumptions together,
   described as one product.

`misc.md` has at least a Requested section, and Assumptions and Design where they make sense.

Quote the user's words when the request is made. Reconstructing them later from transcripts loses
some.

## Writing specs

- Name crates by their actual names in prose, headings, navigation, diagrams and dependency
  descriptions, as requested in [Miscellaneous](../misc.md#actual-crate-names). A Rust type name
  such as `FavaEvents` names that type; it is not a prose alias for `fava-events`. Preserve literal
  Rust identifiers and verbatim user quotations.
- Specs state what fava2 is and does. Keep exclusions brief.
- A design decision that fills a gap the ledger leaves is allowed. It must not add product surface
  the requirements do not need: no invented schema versions, fields, config locations,
  serialization choices, persistence schemas, or lifecycle semantics.
- Decisions that belong to the user and are still undecided are listed as open under
  Assumptions in the spec that needs them. Close them in the spec when they are decided, and
  record the user's decision in the ledger.
- A1. An open entry preserves an undecided product fact; it is not a prompt for a human decision.
  A human-facing request uses the decision-request form in [Miscellaneous](../misc.md#assumptions)
  A3.
- State a rule once. Do not add a sentence that applies a stated general rule to a specific case,
  or that gives an obvious example of it, when the case follows the rule: it adds nothing, and
  reads as if the case were an exception. Write a specific case only when it is a genuine
  exception. The user, 2026-10-22, current Codex conversation (exact session unavailable):
  "if a specific scenario works in the same way as a general scenario then there is literally no
  fucking reason to call out that the specific scenario works in that special fucking manner! …
  \"all buttons can be pushed with a finger. Blue buttons can also be pushed with a finger\"....
  it's not an exception ... not adding ANYTHING NEW".
- Design describes only what holds now. The history of how it got there lives in Requested.
- Refer to nothing that no longer exists. A quote that names a retired document elides the name
  with `…`.
