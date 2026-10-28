#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn relays_script_runs_against_the_ordinary_fixture() {
    let cache = support::event_cache("relays");
    support::against_the_fixture(
        "ordinary",
        "relays",
        "relays.txt",
        &["--event-cache", &cache],
    );
}
