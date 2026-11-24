# The old cache-off plan sends a read rule into storage

The consolidated questions call it settled that arrivals matching only cache-off reads should
stay out of storage. They tell `fava-events` to look at which reads match before saving. The
architecture guide goes the opposite way and says every read consults the cache. The November 2
scope specification describes the current choice: a live read can start with `skip_cache()`.
It skips the stored portion of that read and continues to receive matching arrivals. Ordinary
event storage does not depend on which active reads wanted the event. The subscription builder
passes the option to the observation that decides whether to fetch stored events.
[Old cache-off verdict](../../docs/notes/open-questions.md#1-a-cache-off-scope-does-it-still-write-to-the-cache) ·
[Old guide](../../docs/internals/architecture-overview.md#2-a-scope-is-one-operations-context) ·
[Current scope, A28](../../docs/specs/scope.md#assumptions) ·
[Current subscription builder](../../crates/fava/src/lib.rs)

**Example.** An app asks for fresh posts from relay A today and elects to skip yesterday's
saved posts. That choice changes what this read sees at start. Another user opening a normal
read tomorrow can still see the posts from today if they were stored.

**Advice.** Link both old accounts to the current scope decision. Preserve the separation
that lets the observation choose its initial contents without asking the storage owner to
learn who is watching.
