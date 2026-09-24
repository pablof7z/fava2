# Requirements

fava2 keeps two kinds of product documents, and they must not blur:

- `docs/EXPLICIT_REQUIREMENTS.md`, the **ledger**, records what the user asked for, in the user's
  terms: what holds now, and how it got there.
- `docs/specs/`, the **specs**, describes the product as designed: the user's requirements plus
  the design decisions made to satisfy them. How the specs are organized and written is in
  [Documentation](documentation.md).

The ledger exists so that the user's intent stays recoverable no matter how much design
accumulates around it. It is the only product document that contains no agent invention.

## What the ledger is for

- **Arbitration.** When a spec and the user's intent disagree, the ledger wins.
- **Holding the line.** An entry states what holds now, including what is not part of the
  product, so a later agent does not reintroduce something the user rejected.
- **Safe redesign.** A spec can be rewritten from scratch and checked against the ledger: nothing
  the user asked for may be lost, and nothing the user did not ask for may appear as a
  requirement.

## What goes in the ledger

Every request, demand, correction, and desire the user stated or explicitly confirmed:
behavior, constraints, and process requirements.

- Record requests in the user's terms. Tighten the wording only where that loses nothing.
- **Changes of direction.** When the user asks for one thing and later changes their mind, keep
  both statements, in order, with dates, and say that the later one changes the earlier: "The
  user first asked for optional transformers (2026-09-18); on 2026-09-21 they decided against
  them because …". The entry must make clear which statement holds now.
- **Reactions.** When the user answers an agent ("yes", "go", "I don't care", "A3: --add is not
  required"), record the answer with what it answered, rephrased: "An agent suggested …; the user
  agreed." Quote the user's words too when they add meaning. The agent's proposal enters the
  ledger only as the context of an explicit answer.
- Mark something the user floated but did not settle as an idea. An example the user gives is
  still just an example, not settled syntax or an implementation decision.
- Leave out agent decisions, proposals, and findings the user did not explicitly answer, even ones
  the user did not object to: cache keys, file locations, algorithms, measurements, purposes the
  agent attributed to a request. These belong in the specs, or nowhere.
- A user's silence is not confirmation.
- Keep no references to documents, files, or other things that no longer exist. Describe a
  retired artifact by what it was ("a single product specification file"), not by its name.
- Organize entries by area, matching the files in `docs/specs/`. A demand that fits no area goes
  under Miscellaneous, matching [misc.md](../misc.md).

Test for an entry: could the user point to where they said it? If not, it belongs in a spec.

## When the user adds or changes a requirement

1. Record it in the ledger. When it changes an earlier entry, keep the earlier statement and
   mark it as changed by the new one.
2. Quote the user's words in the Requested section of every spec it affects: the area it is
   about, and every other area it constrains explicitly or implicitly. Something said about
   adapters can constrain transformers; both specs quote it. A demand that fits no area goes in
   `docs/specs/misc.md`, so nothing is lost for lack of an area file.
3. Update the affected specs' Assumptions and Design, or name the unresolved product decision in
   the spec before implementing.
4. Check that the specs no longer contradict the ledger.
