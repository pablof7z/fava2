use std::process::Command;

#[test]
fn full_publication_progress_scenarios_use_shared_fixtures() {
    let runner = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/e2e-support/live/run-supervised.py"
    );
    let ordinary_relay = std::env::var_os("FAVA_E2E_ORDINARY_RELAY_BIN")
        .expect("FAVA_E2E_ORDINARY_RELAY_BIN must name the declared ordinary relay executable");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(env!("CARGO_BIN_EXE_fava2-publication-progress"))
        .env("FAVA_E2E_PROFILE", "publication-progress")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .status()
        .expect("start the shared E2E launcher");
    assert!(status.success(), "shared E2E launcher failed: {status}");
}
