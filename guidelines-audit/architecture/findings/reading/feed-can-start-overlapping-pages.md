# The feed checks for an active page separately from reserving one

**Source-confirmed interleaving.** The next page is meant to wait while an earlier page on the
same head and relay is in flight. `fava-feed` checks this under the pages lock, releases the
lock, computes the new page, then takes the lock again to add it. Adding checks that the source
is still active and the relay is still wanted for those filters. It does not check whether
another call already reserved a page for that head and relay in the meantime.
[Initial in-flight test](../../../../crates/fava-feed/src/lib.rs#L887-L916) ·
[Construction and add](../../../../crates/fava-feed/src/lib.rs#L945-L987) ·
[Registration checks](../../../../crates/fava-feed/src/lib.rs#L1471-L1490) ·
[Separate in-flight read](../../../../crates/fava-feed/src/lib.rs#L1596-L1603)

Two simultaneous calls can both see no earlier page and register the same request window.
An application call and the internal retry path can also overlap. Page requests are configured
to avoid sharing, so the normal relay sharing rule is no fallback here. Both answers can then
count toward the completed page total. This result comes from the interleaving in source.
[Independent relay requests](../../../../crates/fava-feed/src/lib.rs#L352-L379) ·
[Internal retry](../../../../crates/fava-feed/src/lib.rs#L1098-L1111) ·
[Page count](../../../../crates/fava-feed/src/lib.rs#L1426-L1449)

**Advice.** Make one operation on the existing page owner reserve a flight for one head and
relay or replace its pending count. Check route and phase at reservation. Keep actual subscribe
calls and callbacks outside the lock. A controlled overlap between a caller and a reply should
leave one open page and the latest waiting count.
