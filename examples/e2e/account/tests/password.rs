#![cfg(unix)]
use std::path::PathBuf;

#[path = "pty.rs"]
mod pty;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_account"))
}

#[test]
fn import_masks_the_password() {
    pty::import_masks_the_password(&binary());
}

#[test]
fn cancelling_returns_the_error() {
    pty::cancelling_returns_the_error(&binary());
}

#[test]
fn a_wrong_password_returns_the_error() {
    pty::a_wrong_password_returns_the_error(&binary());
}

#[test]
fn a_password_is_taken_verbatim() {
    pty::a_password_is_taken_verbatim(&binary());
}

#[test]
fn hex_and_nsec_keys_ask_for_no_password() {
    pty::hex_and_nsec_keys_ask_for_no_password(&binary());
}
