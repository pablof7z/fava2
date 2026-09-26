use std::path::{Path, PathBuf};

#[path = "scenarios.rs"]
mod scenarios;

fn against_the_fixture(name: &str) {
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
    let script = std::fs::read_to_string(manifest.join("scripts").join(name))
        .unwrap_or_else(|error| panic!("read scripts/{name}: {error}"));
    scenarios::against_the_fixture(
        &runner,
        Path::new(env!("CARGO_BIN_EXE_account")),
        name,
        &script,
        &[
            ("FAVA_E2E_ORDINARY_RELAY_BIN", &ordinary_relay),
            ("FAVA_E2E_NIP01_WIRE_BIN", &verifier),
        ],
        None,
    );
}

#[test]
fn events_script_runs_against_the_ordinary_fixture() {
    against_the_fixture("events.txt");
}

#[test]
fn publish_script_runs_against_the_ordinary_fixture() {
    against_the_fixture("publish.txt");
}

#[test]
fn auth_script_runs_against_the_authenticating_fixture() {
    against_the_fixture("auth.txt");
}
