use std::path::PathBuf;
use std::process::Command;

#[test]
fn seven_real_nip42_scenarios_share_one_supervised_lifecycle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let runner = manifest.join("../../crates/e2e-support/live/run-supervised.py");
    let app = env!("CARGO_BIN_EXE_fava2-relay-auth");
    let verifier = std::env::var_os("FAVA_E2E_NIP01_WIRE_BIN")
        .map(PathBuf::from)
        .expect("FAVA_E2E_NIP01_WIRE_BIN must name the prepared shared verifier");
    let temporary = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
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
