# The profile design still describes a module without live reading

**Confirmed documentation conflict.** The design says `fava-profile` depends only on event drafts,
shared values, and JSON support. It says querying belongs elsewhere. Its later numbered assumption,
manifest, and public API describe a live profile read built on `fava` and `fava-live`. An agent
following only the main design could remove a supported operation or create a second place to read
profiles.
[Design text](../../docs/specs/profile.md#L130) ·
[Live reading decision](../../docs/specs/profile.md#L92) ·
[Actual dependencies](../../crates/fava-profile/Cargo.toml#L9) ·
[Public operation](../../crates/fava-profile/src/lib.rs#L18)

**Advice.** Update the design to say that `fava-profile` specifies what counts as a profile read
and delegates delivery and event selection to the ordinary library operations. Keep the live API
in the design and remove the obsolete dependency claim. This concerns principles I and II.
