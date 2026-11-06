#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn routing_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("routing");
    support::against_the_fixture(
        "ordinary",
        "routing",
        &[
            "relay={relay}",
            "indexer={indexer}",
            "fallback={fallback}",
            &cache,
        ],
    );
}
