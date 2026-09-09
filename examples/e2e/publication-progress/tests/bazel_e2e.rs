use std::path::PathBuf;
use std::process::Command;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

#[test]
fn full_publication_progress_scenarios_use_shared_fixtures() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/publication-progress/publication-progress");
    let ordinary_relay_runfile = match option_env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE") {
        Some(path) => path,
        None => panic!("Bazel must declare the ordinary relay runfile path"),
    };
    let ordinary_relay = runfile(ordinary_relay_runfile);
    let temporary = std::env::var("TEST_TMPDIR").expect("Bazel writable test directory");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(app)
        .env("FAVA_E2E_PROFILE", "publication-progress")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .env("TMPDIR", &temporary)
        .env("FAVA_E2E_FIXTURE_CACHE", &temporary)
        .status()
        .expect("start the shared E2E launcher");
    assert!(status.success(), "shared E2E launcher failed: {status}");
}
