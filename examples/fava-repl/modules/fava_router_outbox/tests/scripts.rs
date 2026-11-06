#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn routing_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture(
        "ordinary",
        "routing",
        &["relay={relay}", "indexer={indexer}", "fallback={fallback}"],
    );
}
