use std::process::Command;

#[test]
fn full_local_query_and_routing_scenario_uses_shared_fixtures() {
    let runner = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/e2e-support/live/run-supervised.py"
    );
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(env!("CARGO_BIN_EXE_fava2-relay-query-routing-explorer"))
        .status()
        .expect("start the shared E2E launcher");
    assert!(status.success(), "shared E2E launcher failed: {status}");
}
