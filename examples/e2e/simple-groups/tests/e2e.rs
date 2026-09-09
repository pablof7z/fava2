use std::process::Command;

#[test]
fn full_simple_groups_scenario_uses_shared_fixtures() {
    let runner = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/e2e-support/live/run-supervised.py"
    );
    let ordinary_relay = std::env::var_os("FAVA_E2E_ORDINARY_RELAY_BIN")
        .expect("FAVA_E2E_ORDINARY_RELAY_BIN must name the declared ordinary relay executable");
    let group_relay = std::env::var_os("FAVA_E2E_GROUP_RELAY_BIN")
        .expect("FAVA_E2E_GROUP_RELAY_BIN must name the prepared Verse relay executable");
    let verifier = std::env::var_os("FAVA_E2E_NIP01_WIRE_BIN")
        .expect("FAVA_E2E_NIP01_WIRE_BIN must name the declared NIP-01 verifier executable");
    let status = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(env!("CARGO_BIN_EXE_simple-groups"))
        .env("FAVA_E2E_PROFILE", "simple-groups")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .env("FAVA_E2E_GROUP_RELAY_BIN", group_relay)
        .env("FAVA_E2E_NIP01_WIRE_BIN", verifier)
        .status()
        .expect("start the shared E2E launcher");
    assert!(status.success(), "shared E2E launcher failed: {status}");
}
