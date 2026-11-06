#![cfg(unix)]
use std::path::PathBuf;

mod pty;
#[path = "../../../tests/support.rs"]
mod support;

use support::binary;

fn relay_script() -> PathBuf {
    support::fixture_file("run-publication-relay.py")
}

#[test]
fn a_live_publication_is_a_chip_that_follows_it() {
    pty::a_live_publication_is_a_chip_that_follows_it(&binary(), &relay_script());
}

#[test]
fn a_chip_is_expanded_collapsed_and_removed_from_the_keyboard() {
    pty::a_chip_is_expanded_collapsed_and_removed_from_the_keyboard(&binary());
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

#[test]
fn a_resize_that_arrives_with_a_cursor_answer_does_not_end_the_program() {
    pty::a_resize_that_arrives_with_a_cursor_answer_does_not_end_the_program(&binary());
}
