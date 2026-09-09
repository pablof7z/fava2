use std::path::PathBuf;
use std::process::Command;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn external_runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory")).join(path)
}

#[test]
fn full_local_query_and_routing_scenario_uses_shared_fixtures() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/relay-query-routing-explorer/relay-query-routing-explorer");
    let relay =
        external_runfile("rules_rust++crate+crates__nostr-rs-relay-0.8.12/nostr-rs-relay__bin");
    let temporary = std::env::var("TEST_TMPDIR").expect("Bazel writable test directory");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(app)
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", relay)
        .env("TMPDIR", &temporary)
        .env("FAVA_E2E_FIXTURE_CACHE", &temporary)
        .status()
        .expect("start the shared E2E launcher");
    assert!(status.success(), "shared E2E launcher failed: {status}");
}
