#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn subscribe_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("subscribe");
    support::against_the_fixture(
        "ordinary",
        "subscriptions",
        "subscribe.txt",
        &["--event-cache", &cache],
    );
}

#[test]
fn query_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("query");
    support::against_the_fixture(
        "ordinary",
        "subscriptions",
        "query.txt",
        &["--event-cache", &cache, "--routers", "fallback"],
    );
}

#[test]
fn staleness_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("staleness");
    support::against_the_fixture(
        "ordinary",
        "subscriptions",
        "staleness.txt",
        &["--event-cache", &cache],
    );
}
