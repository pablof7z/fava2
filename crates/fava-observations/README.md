# fava-observations

Owns event reads: filters, final selection, limits, live results and the records each observation
holds. Seeds come from the assembly-provided Events query; changes arrive from Events. This crate
does not route requests or retain relay REQs.

`Request` accepts fixed filters or a `Live<Vec<Filter>>`. An observation exposes its applied filters
and records as live values. Subscriptions uses the filters to maintain relay demand. Query and
count use the same selection rules; count ignores filter limits.

Replacement removes an old version from ordinary filters but preserves it through an explicit-id
filter. Deletion and expiry remove it from either. An incoming change refreshes only observations
holding an affected id or matching its record. Opening reads a best-effort seed, without an atomic
handoff between seed and live changes.
