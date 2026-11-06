#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn subscribe_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("subscribe");
    support::against_the_fixture(
        "ordinary",
        "subscriptions-subscribe",
        &["relay={relay}", "fallback={fallback}", &cache],
    );
}

#[test]
fn req_debounce_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "subscriptions-req-debounce", &["relay={relay}"]);
}

#[test]
fn multiplexing_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "subscriptions-multiplexing", &["relay={relay}"]);
}

#[test]
fn staleness_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("staleness");
    support::against_the_fixture(
        "ordinary",
        "subscriptions-staleness",
        &["relay={relay}", &cache],
    );
}
