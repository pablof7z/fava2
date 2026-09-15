use std::path::PathBuf;
use std::process::Command;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn external_runfile(name: &str) -> PathBuf {
    let root = PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"));
    let matches = std::fs::read_dir(&root)
        .expect("read Bazel runfiles directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(name))
        .filter(|candidate| candidate.is_file())
        .collect::<Vec<_>>();
    assert_eq!(
        matches.len(),
        1,
        "expected exactly one declared runfile named {name}"
    );
    matches.into_iter().next().unwrap()
}

#[test]
fn full_local_query_and_routing_scenario_uses_shared_fixtures() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/relay-query-routing-explorer/relay-query-routing-explorer");
    let relay = external_runfile("nostr-rs-relay__bin");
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
