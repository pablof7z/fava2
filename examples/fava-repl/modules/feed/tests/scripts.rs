#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn feed_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("feed");
    support::against_the_fixture("ordinary", "feed", "feed.txt", &["--event-cache", &cache]);
}
