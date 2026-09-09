use std::path::PathBuf;
use std::process::Command;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

#[test]
fn seven_real_nip42_scenarios_share_one_supervised_lifecycle() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/relay-auth/relay-auth");
    let verifier = runfile("examples/crates/e2e-support/nip01-wire");
    let temporary = std::env::var("TEST_TMPDIR").expect("Bazel writable test directory");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(app)
        .env("TMPDIR", temporary)
        .env("FAVA_E2E_PROFILE", "auth-matrix")
        .env("FAVA_E2E_NIP01_WIRE_BIN", verifier)
        .status()
        .expect("start the shared NIP-42 fixture lifecycle");
    assert!(
        status.success(),
        "shared relay-auth lifecycle failed: {status}"
    );
}
