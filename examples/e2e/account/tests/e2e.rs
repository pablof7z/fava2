use std::path::{Path, PathBuf};

#[path = "scenarios.rs"]
mod scenarios;

#[test]
fn profile_script_runs_against_the_ordinary_fixture() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let runner = manifest.join("../../crates/e2e-support/live/run-supervised.py");
    let ordinary_relay = PathBuf::from(
        std::env::var_os("FAVA_E2E_ORDINARY_RELAY_BIN")
            .expect("FAVA_E2E_ORDINARY_RELAY_BIN must name the declared ordinary relay executable"),
    );
    let verifier = PathBuf::from(
        std::env::var_os("FAVA_E2E_NIP01_WIRE_BIN")
            .expect("FAVA_E2E_NIP01_WIRE_BIN must name the declared NIP-01 verifier executable"),
    );
    let script = std::fs::read_to_string(manifest.join("scripts/profile.txt"))
        .expect("read scripts/profile.txt");
    scenarios::against_the_ordinary_relay(
        &runner,
        Path::new(env!("CARGO_BIN_EXE_account")),
        &script,
        &[
            ("FAVA_E2E_ORDINARY_RELAY_BIN", &ordinary_relay),
            ("FAVA_E2E_NIP01_WIRE_BIN", &verifier),
        ],
        None,
    );
}
