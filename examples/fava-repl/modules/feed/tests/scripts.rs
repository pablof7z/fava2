#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn feed_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("feed");
    support::against_the_fixture("ordinary", "feed", "feed.txt", &["--event-cache", &cache]);
}

#[test]
fn relays_script_runs_against_the_feed_fixture() {
    let cache = support::event_cache("feed-relays");
    support::against_the_fixture("feed", "feed", "relays.txt", &["--event-cache", &cache]);
}

#[test]
fn following_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("feed-following");
    support::against_the_fixture(
        "ordinary",
        "feed",
        "following.txt",
        &["--event-cache", &cache],
    );
}
