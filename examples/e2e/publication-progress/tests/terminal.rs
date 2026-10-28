#![cfg(unix)]
use std::path::PathBuf;

#[path = "pty.rs"]
mod pty;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_publication-progress"))
}

fn relay_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/e2e-support/live/run-publication-relay.py")
}

#[test]
fn a_live_publication_is_drawn_as_a_card_that_follows_it() {
    pty::a_live_publication_is_drawn_as_a_card_that_follows_it(&binary(), &relay_script());
}

#[test]
fn summaries_stay_inline_and_scroll_with_the_output() {
    pty::summaries_stay_inline_and_scroll_with_the_output(&binary());
}

#[test]
fn a_row_is_selected_and_its_action_runs_as_a_typed_line() {
    pty::a_row_is_selected_and_its_action_runs_as_a_typed_line(&binary());
}

#[test]
fn a_refusing_relay_can_be_retried_from_its_row() {
    pty::a_refusing_relay_can_be_retried_from_its_row(&binary(), &relay_script());
}

#[test]
fn a_card_works_on_the_last_rows_and_through_a_resize() {
    pty::a_card_works_on_the_last_rows_and_through_a_resize(&binary());
}

#[test]
fn a_card_can_be_hidden_and_shown_again() {
    pty::a_card_can_be_hidden_and_shown_again(&binary());
}
