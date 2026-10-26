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
fn status_is_json() {
    scenarios::status_is_json(&binary());
}

#[test]
fn signing_without_an_account_fails() {
    scenarios::signing_without_an_account_fails(&binary());
}
