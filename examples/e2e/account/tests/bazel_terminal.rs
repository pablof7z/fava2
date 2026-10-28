#![cfg(unix)]
use std::path::PathBuf;

#[path = "pty.rs"]
mod pty;

fn binary() -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join("examples/e2e/account/account")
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

#[test]
fn the_viewport_changes_height_with_the_edit() {
    pty::the_viewport_changes_height_with_the_edit(&binary());
}

#[test]
fn a_second_line_shows_below_the_first_on_the_last_rows() {
    pty::a_second_line_shows_below_the_first_on_the_last_rows(&binary());
}

#[test]
fn a_window_resize_keeps_the_editor_working() {
    pty::a_window_resize_keeps_the_editor_working(&binary());
}

#[test]
fn tab_completes_and_lists_choices() {
    pty::tab_completes_and_lists_choices(&binary());
}

#[test]
fn up_recalls_the_previous_line() {
    pty::up_recalls_the_previous_line(&binary());
}

#[test]
fn a_paste_with_line_breaks_does_not_submit() {
    pty::a_paste_with_line_breaks_does_not_submit(&binary());
}

#[test]
fn a_missing_argument_is_asked_for() {
    pty::a_missing_argument_is_asked_for(&binary());
}

#[test]
fn control_d_ends_the_session() {
    pty::control_d_ends_the_session(&binary());
}
