# A second filter can stop a relay from paging

**Documented trade-off.** fava-feed opens an independent subscription for each source filter so an
answer belongs to that filter. The routers can still add multiple filter variants for one relay to
the same request. When this happens, fava-feed shows the relay as `Unpaged` and never asks that
request for older pages. Each filter needs its own oldest point to establish how far back its
results reached.
[Feed specification](../../docs/specs/feed.md#L226)
[Example of two filters on one relay](../../docs/specs/feed.md#L413)
[Feed cursor decision](../../crates/fava-feed/src/lib.rs#L747)

For example, one router asks a relay for Alice and Bob together. Another adds a request for Bob to
the same relay. The feed may keep showing live notes while older notes from that relay become
unavailable. The public relay status reports this.

**Advice.** Treat this as a product trade-off. Keep the limit if one feed omitting some older pages
is acceptable. If the feed must page these cases, compare having ordinary request handling remove
redundant coverage with giving each genuinely different filter its own answer. Avoid guessing page
positions from saved events. This serves principles I, III and IV.
