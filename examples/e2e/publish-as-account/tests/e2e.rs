use std::process::Command;

#[test]
fn account_signing_and_publication_scenarios_use_shared_fixtures() {
    let runner = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/e2e-support/live/run-supervised.py"
    );
    let ordinary_relay = std::env::var_os("FAVA_E2E_ORDINARY_RELAY_BIN")
        .expect("FAVA_E2E_ORDINARY_RELAY_BIN must name the declared ordinary relay executable");
    let verifier = std::env::var_os("FAVA_E2E_NIP01_WIRE_BIN")
        .expect("FAVA_E2E_NIP01_WIRE_BIN must name the declared NIP-01 verifier executable");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(env!("CARGO_BIN_EXE_publish-as-account"))
        .env("FAVA_E2E_PROFILE", "ordinary-auth-decline")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .env("FAVA_E2E_NIP01_WIRE_BIN", verifier)
        .status()
        .expect("start the shared publish-as-account fixture lifecycle");
    assert!(
        status.success(),
        "shared publish-as-account lifecycle failed: {status}"
    );
}
