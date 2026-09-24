# Provenance: how the ledger and the specs were produced

A method, not a specification. It records how `docs/EXPLICIT_REQUIREMENTS.md` and the `Requested`
sections of `docs/specs/` were built from the user's sessions, so the work can be repeated and
checked.

## Source

The user's own words are recovered from the coding-agent sessions with digdig, not by grepping
transcripts. The digdig workspace `fava` covers `~/Work/fava2` and the repositories it replaced or
serves (`~/Work/fava`, `~/Work/nmp`). `digdig pipeline run base fava` imports the sessions; every
user message in the archive (`digdig.json`) carries `author: person` or `author: agent`, so text
that a harness, an orchestrator, or a subagent put in the user's slot is not taken as his.

## Extraction

`provenance/build.py` reads the archive and writes `tmp/provenance/{fava2,predecessors}-person.jsonl`
(ignored by git):

- every message with `author: person`, in full: long messages are expanded from their
  `[attachmentN]` placeholders, which the archive keeps apart;
- his slash-command arguments and goal objectives, which the archive keeps as injected parts;
- his answers to `AskUserQuestion` (the question and options are the agent's, the choice is his);
- the last agent message before each message, so an answer such as "yes" is recorded with what it
  answered;
- forked-session copies of a message folded into one row.

## Labeling

Two independent labelers tagged every message with the areas it is mainly about and the areas it
constrains, and with what kind of message it is (requirement, correction, reaction, idea, process,
not a demand). The labels are a safety net: nothing he said is lost only because no area file
existed for it. Each area's writer received every message either labeler tagged for the area.

## Writing and checking

One agent wrote each area file, its part of the ledger, and a coverage report that accounts for
every message it was given (quoted, or omitted with a reason). A second, independent agent then
checked the file: each quote against the session, each reaction against what the agent had said,
changes of direction, completeness (every omitted message re-read), assumptions, and the Design
against the code on `master`. A third pass confirmed the fixes, and a last pass compared the areas
with one another.

Two scripts check what a script can:

- `provenance/check_quotes.py <spec>...` verifies that every `Requested` quote occurs verbatim in
  a message of the session named in its stamp, with the stamp's time.
- `provenance/fix_trims.py [--check] <spec>...` marks a quote that does not begin or end at the
  message boundary with `…` (the rule is: shorten a quote only with `…`).

`provenance/escape_tags.py <spec>...` escapes tag-like text inside quotes so Markdown shows it.

Run them with `PROVENANCE_CORPUS=<dir with the *-person.jsonl files>` if the corpus is not in
`tmp/provenance`.

## Limits

- A message whose long text the archive could not recover, such as a pasted placeholder without
  content, is not quoted.
- The agent side of some early sessions is missing from the archive; a reaction whose agent message
  cannot be recovered is left out or given only the context that can be verified.
- Text from a forked session is quoted under the session where it first appears.
