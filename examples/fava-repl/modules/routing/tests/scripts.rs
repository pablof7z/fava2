#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn routing_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("routing");
    support::against_the_fixture(
        "ordinary",
        "routing",
        "routing.txt",
        &["--event-cache", &cache, "--routers", "app,outbox,fallback"],
    );
}
