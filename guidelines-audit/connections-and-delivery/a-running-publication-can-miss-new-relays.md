# A running publication can miss a newly added relay

The app and fallback routers report completion on their first answer while still updating held
routes. `fava-publications` drops its route at completion, even if delivery remains active. With
relay A’s reply outstanding, adding relay B will leave B out of that publication. Decide when
destinations stop changing, then make the route and the publication interpret completion the
same way. Source trace.

[App router](../../crates/routers/app/src/lib.rs#L103) ·
[Fallback router](../../crates/routers/fallback/src/lib.rs#L143) ·
[Route refresh](../../crates/fava-routing/src/lib.rs#L323) ·
[Publication stops listening](../../crates/fava-publications/src/lib.rs#L966) ·
[Publication stores the finished flag](../../crates/fava-publications/src/lib.rs#L1145) ·
[Live router lists](../../docs/specs/routing.md#L960) ·
[Route completion](../../docs/specs/routing.md#L1149) ·
[Earlier decision about live lists](../../docs/specs/publications.md#L877)
