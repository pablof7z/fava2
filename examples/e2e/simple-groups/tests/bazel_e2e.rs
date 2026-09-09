use std::path::PathBuf;
use std::process::Command;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn required_runfile(value: Option<&'static str>, description: &str) -> &'static str {
    match value {
        Some(path) => path,
        None => panic!("Bazel must declare the {description} runfile path"),
    }
}

#[test]
fn full_simple_groups_scenario_uses_shared_fixtures() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/simple-groups/simple-groups");
    let ordinary_relay = runfile(required_runfile(
        option_env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE"),
        "ordinary relay",
    ));
    let group_relay = runfile(required_runfile(
        option_env!("FAVA_E2E_GROUP_RELAY_RUNFILE"),
        "Verse relay",
    ));
    let verifier = runfile(required_runfile(
        option_env!("FAVA_E2E_NIP01_WIRE_RUNFILE"),
        "NIP-01 verifier",
    ));
    let temporary = std::env::var("TEST_TMPDIR").expect("Bazel writable test directory");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(app)
        .env("TMPDIR", &temporary)
        .env("FAVA_E2E_FIXTURE_CACHE", &temporary)
        .env("FAVA_E2E_PROFILE", "simple-groups")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .env("FAVA_E2E_GROUP_RELAY_BIN", group_relay)
        .env("FAVA_E2E_NIP01_WIRE_BIN", verifier)
        .status()
        .expect("start the shared E2E launcher");
    assert!(status.success(), "shared E2E launcher failed: {status}");
}
