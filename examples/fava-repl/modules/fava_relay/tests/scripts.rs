#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn relays_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("relays");
    support::against_the_fixture("ordinary", "relays-pool", &["relay={relay}", &cache]);
}

#[test]
fn relays_liveness_showcase_runs_end_to_end() {
    // Strip terminal-only `/expand` directives so the full showcase runs headlessly against its
    // own disposable loopback liveness relays. Real terminal PoolCard rendering and PID teardown
    // are verified by `relays_liveness_terminal`.
    let script: String = support::script("relays-liveness")
        .lines()
        .filter(|line| !line.starts_with('/'))
        .map(|line| format!("{line}\n"))
        .collect();
    let run = support::run(&script);
    support::assert_script(&run, "relays-liveness", &script);
}
