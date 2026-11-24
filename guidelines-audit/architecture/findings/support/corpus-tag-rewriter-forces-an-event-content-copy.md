# Rewriting corpus tags forces an unrelated event content copy

**Confirmed from source.** `event-samples` receives an owned template. Its loop clones the content
string before sending the whole template to `rewrite_tags`. That helper uses only the kind and
tags. The original content is then dropped and the copy goes to `EventBuilder`. This does one
extra content allocation and copy for each nonempty event in a corpus. It also makes it look as
though tag rewriting depends on the content when it does not.
[Tag rewriter](../../../../examples/crates/event-samples/src/lib.rs#L254-L294) ·
[Corpus loop](../../../../examples/crates/event-samples/src/lib.rs#L332-L357)

**Advice.** Let the tag rewriter take the kind and owned tags. Move the existing content string to
the builder. Keep the reference choices with `event-samples`: choosing earlier event IDs and
coordinates is corpus policy. Signing and event identity still belong to the library.
