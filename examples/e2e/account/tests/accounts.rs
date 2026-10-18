use std::path::{Path, PathBuf};

#[path = "scenarios.rs"]
mod scenarios;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_account"))
}

fn script(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts")
        .join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[test]
fn accounts_script_passes() {
    scenarios::checked_in(&binary(), "accounts.txt", &script("accounts.txt"));
}

#[test]
fn selection_script_passes() {
    scenarios::checked_in(&binary(), "selection.txt", &script("selection.txt"));
}

#[test]
fn results_are_json() {
    scenarios::results_are_json(&binary());
}

#[test]
fn failures_end_the_script() {
    scenarios::failures_end_the_script(&binary());
}

#[test]
fn environment_values_are_read_by_name() {
    scenarios::environment_values_are_read_by_name(&binary());
}
