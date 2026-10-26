use std::path::{Path, PathBuf};

#[path = "scenarios.rs"]
mod scenarios;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn binary() -> PathBuf {
    runfile("examples/e2e/account/account")
}

fn script(name: &str) -> String {
    let path = runfile("examples/e2e/account/scripts").join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", Path::new(&path).display()))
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
