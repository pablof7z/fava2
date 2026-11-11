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

#[test]
fn close_on_eose_script_starts_its_own_relays() {
    // Headless regression retains narration and wire assertions. Real terminal runs verify
    // the Enter pauses and traffic-card presentation separately.
    let script: String = support::script("subscriptions-close-on-eose")
        .lines()
        .filter(|line| !line.starts_with('/') && !line.starts_with("print!(input!("))
        .map(|line| format!("{line}\n"))
        .collect();
    let run = support::run(&script);
    support::assert_script(&run, "subscriptions-close-on-eose", &script);
}
