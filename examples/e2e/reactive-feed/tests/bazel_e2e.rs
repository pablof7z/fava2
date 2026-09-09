use std::path::PathBuf;
use std::process::Command;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

#[test]
fn retained_reactive_feed_uses_shared_real_fixtures() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/reactive-feed/reactive-feed");
    let ordinary_relay = runfile(env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE"));
    let verifier = runfile(env!("FAVA_E2E_NIP01_WIRE_RUNFILE"));
    let temporary = std::env::var("TEST_TMPDIR").expect("Bazel writable test directory");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(app)
        .env("TMPDIR", &temporary)
        .env("FAVA_E2E_PROFILE", "reactive-feed")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .env("FAVA_E2E_NIP01_WIRE_BIN", verifier)
        .status()
        .expect("start the shared E2E launcher");
    assert!(status.success(), "shared E2E launcher failed: {status}");
}
