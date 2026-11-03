#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn subscribe_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("subscribe");
    support::against_the_fixture(
        "ordinary",
        "subscriptions",
        "subscribe.txt",
        &["relay={relay}", "fallback={fallback}", &cache],
    );
}

#[test]
fn staleness_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("staleness");
    support::against_the_fixture(
        "ordinary",
        "subscriptions",
        "staleness.txt",
        &["relay={relay}", &cache],
    );
}
