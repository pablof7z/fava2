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

## Writing proposals

A proposal argues for a design before it is a spec. It is organized by crate, not by cross-cutting
scenario: one section per crate the change affects — not every crate in the system — states what
that crate owns, what state transitions it causes, what public interfaces it provides, and what
public interfaces of other crates it consumes, and actually proposes those public interfaces —
meaningful inputs, results and shapes, not just ownership prose or method names — enough to judge
the direction; it need not be exhaustive. A crate's own local algorithms, flags and corner
cases are deferred to that crate's own design once its external contract is settled; they do not
belong in the proposal. Current implementation, tests or code carry no authority over what a
proposal proposes. Each crate's section states its contract positively and compactly: no preamble
describing the document itself, no catalogue of what the crate is not, and no boilerplate repeated
section to section.

## Writing specs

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
- Design describes only what holds now. The history of how it got there lives in Requested.
- Refer to nothing that no longer exists. A quote that names a retired document elides the name
  with `…`.
