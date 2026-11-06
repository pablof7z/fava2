# The rules in AGENTS.md and the words behind them

A record, not a specification. One imperative per line, then the ids of the user's messages behind it. The
ids (`f…`, `p…`) are rows of the corpus that `provenance/build.py` extracts into `tmp/provenance/`; rows
before 2026-09-03 were typed in NMP and Fava sessions. This is not the text of `AGENTS.md`.

## (a) Product authority, ledger vs specs, decision standard

Carried over from DigDig's AGENTS.md, adapted. Adopted because the user asked fava2 to store and produce
specs "exactly the same" as DigDig (f00727); the DigDig rules rest on the user's words in that repository
(`~/Work/dig/docs/EXPLICIT_REQUIREMENTS.md`, sections Architecture and implementation, Documentation).

1. The ledger `docs/EXPLICIT_REQUIREMENTS.md` holds what the user asked for; `docs/specs/` holds the design;
   keep both per `docs/specs/meta/`. Record what converges and commit it. — f00727, p01386
2. Only the user's words or explicit confirmations are the user's; agent proposals are assumptions, never
   presented as the user's rules. Extrapolate freely as design. — p00866, f00724, p02581
3. Never invent product surface to make a spec feel complete ("when did I say I wanted that??",
   DigDig ledger). — p01573, p02606
4. Decide by what is right for the product now: existing code, tests, docs, rules and consumers
   have "ZERO bearing"; a hack a document "accepted" is not accepted. — p02570, f00373, p00177,
   p01465, p01534
5. No backwards compatibility: there are no external consumers; clean architecture is the priority.
   — p00178, p00300, f00398
6. Consider a design whole; complexity must be stated and earned. — p02563, p02553, p00712
7. A new architectural boundary is checked with the user first. — p02127, p02132
8. Say what a feature the user casually asks for costs elsewhere before building it. — f00344, f00345

## (b) Working with the user

9. Decide implementation, order of work and deletions the user asked for yourself. Except: ask before
   adding safety machinery; don't build on a design the user hasn't converged on; a brainstorm is not a
   go-ahead; subjective calls go on the pad with context, examples, a code sample. — p01357,
   p01356, f00711, p02102, f00401, p01481, p01234, p00443, p00444
10. Never ask the user to decide without the context to decide. — p00218, p01836, p00275
11. Hold your own view; don't just agree with the user; say when the user's idea is bad. — p00486, f00175,
    f00577, p01743, p01923
12. Run commands yourself; never hand the user commands. — p00421, p00430
13. The user's questions are real questions: have an agent check, then explain. — p01739, f00330
14. Keep going to the end; don't stop midway or ask permission to investigate. — p00145, f00708,
    p02504, f00701
15. Write in the laconic mode of `~/.claude/CLAUDE.md`, never context-free; too high level is also
    wrong. — p02217, p01765, p01770, p02370, p01297, p00137
16. Plain words: no internal jargon or change slugs unexplained; never "load bearing" or
    "invariant". — p00777, f00709, p01313, p01321, p00547
17. No apologies; say what to do; report only what changes the user's action or waits on the user. — p01221,
    p01305, p01012, f00562
18. Use code samples and examples; a brief pad when exploring a topic with the user. — f00660, f00661,
    p00275
19. Don't talk about tests when the subject is design. — p02144, p02320
20. Read the code and read documents (don't grep them) before claiming; check whether it was
    already decided or built. — p00117, p00417, p00779, p01390, p01420, f00164, p00681
21. The session the user talks to orchestrates, tracks and merges; it never researches or codes. —
    p00308, p02271, p02275, p02526, f00285
22. Briefs state outcome, question and goal, not method (delegate-minimal); pass the user's words as the user
    said them; no prompt-optimizer. — p00790, p01740, p01916, f00568, f00093, p01917
23. Steer the agent that has the context instead of starting a new one. — p02283
24. Sonnet for coding and search; Opus (or Fable) for design, review and second opinions. —
    p00980, p01268, f00398, p02526
25. Wait to be woken when an agent finishes; check progress if notices fail; close idle agents. —
    f00702, p02248, p01926, p02085, p02366
26. Scope a multi-agent workflow to one thing first; show results early. — p02620
27. An Opus subagent primed with the user's rules reviews every design decision before the user sees it; an
    agent reviews code, without bike-shedding. — f00398, f00478, p01268, f00712
28. Work in a git worktree; never switch the shared checkout off `master`. — p02164, p01775,
    f00519, p02206, p02249
29. Commit and merge finished work to `master` yourself; unmerged work is not finished. — f00265,
    p01872, p02098, p01871
30. A change does not grow: land it, fix in a follow-up; scope broadly enough not to multiply,
    deletions especially. — p00190, p00719, p00721, p01496, f00614
31. Keep nothing "just in case"; remove dead code without asking. — p01976, p02172, p01128
32. No bureaucracy that stops work; governance is pragmatic, not removed; a red build, even on
    master for a while, is fine while work lands. — p00738, p01000, f00701, p00754, p01772, f00518
33. Remove items from `/Users/pablofernandez/Work/fava2/pads/loose-ends` when they land. — f00397, p02212, f00452
34. Never add security guardrails nobody asked for; test data, keys included, is test data. —
    p02115, p02116
35. Requested behavior works by default, never behind a runtime feature flag. — p00582
36. Fix tooling structurally, not with workarounds; edit files with editor tools, never Python. —
    f00264, p01266, p01516, p01096, p01795
