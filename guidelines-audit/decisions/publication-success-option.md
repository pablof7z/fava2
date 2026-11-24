# A promised publishing option appears in a constructor that lacks it

Pablo asked the library to decide when a publication succeeded, with an app-supplied policy
available when the default is insufficient. The publication spec marks that decision unfinished
in A13a, then says in A27 that `FavaPublications::new` takes the app's `done_when`.
Current assembly calls `FavaPublications::open`, which accepts the store only. Reaching the end of delivery and
satisfying a success policy are different outcomes. All relays could refuse an event and leave
nothing still running.
[Publication assumptions A13a and A27](../../docs/specs/publications.md#assumptions) ·
[Current startup](../../crates/fava/src/lib.rs) ·
[Current publication owner](../../crates/fava-publications/src/lib.rs)

**Local evidence.** `pads/loose-ends`, revision 120, calls the success policy and app-provided
`done_when` unfinished under “Remaining behavior and ergonomics.”

**Advice.** Keep the requested outcome visible as unfinished and describe what the code can
report today. When the work is approved, design one success result at the publication owner.
Give the caller a way to express its policy without reading delivery details and recreating the
library's default.
