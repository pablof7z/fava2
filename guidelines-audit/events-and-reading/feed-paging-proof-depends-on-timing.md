# Feed paging proof depends on timing

**Observed failure.** At commit `8779e084`, the full Bazel test run failed in the public feed
case that checks a relay answers, pages and reaches the end. It timed out on “page asked.” The
immediate uncached isolated run of the fava-feed test target passed. The cause and app impact
remain open.
[Feed test and two explicit page requests](../../crates/fava-feed/src/tests.rs#L1163)

There is a timing-sensitive expectation worth checking first. The case expects an outgoing
request after each of two calls to load older events. The feed can ask again itself when it receives
a page that made no progress. If the automatic request is already in the list when the test counts
requests before its second call, the test waits for a further request that the feed may have no
reason to send. The failed run reported a timeout, so the actual request order remains unknown.
[Test expectation](../../crates/fava-feed/src/tests.rs#L1205)
[Automatic follow-up request](../../crates/fava-feed/src/lib.rs#L1065)

**Advice.** Control when the relay answers each page in the test. Assert the outgoing request and
the final feed state without requiring automatic work to start after a second call. If the
controlled example still fails, trace what the feed and subscription each knew about the request
before changing production behavior. This serves the constitution's design and review rule.
