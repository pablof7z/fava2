# Mapped observations compute event counts and times in two places

**Confirmed duplicate rule.** The plain mapped view walks selected events and updates the
count, newest time and oldest time of each named value. Composed queries use a helper that
reads the same facts from distinct event IDs. Both produce `Seen` for the same meaning and
both require each event to count once. The ordinary path deduplicates values once at insertion.
The composed path deduplicates by event ID in its witness map. The separate deduplication is
justified by the different inputs. Updating the three statistics is the same rule.
[Plain accumulation](../../../../crates/fava-observations/src/mapped.rs#L170-L190) ·
[Plain output and witness projection](../../../../crates/fava-observations/src/mapped.rs#L213-L246) ·
[Witness aggregation](../../../../crates/fava-observations/src/mapped.rs#L23-L39) ·
[Composed consumer](../../../../crates/fava/src/live_query/compose.rs#L10-L24)

**Advice.** Keep the three statistics in one accumulation operation owned by
`fava-observations` and feed it distinct witnesses from each representation. Avoid forcing the
plain reader to allocate a full reverse witness map. Preserve the current rule that a repeated
name in one event counts once and an event named by two query branches counts once.
