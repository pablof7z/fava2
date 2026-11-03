//! The REPL's terminal driven through a real pseudo-terminal: password entry, line editing,
//! completion, and the inline viewport changing height and following a window resize.
#![cfg(unix)]
mod pty;
mod support;

use support::binary;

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
fn a_script_runs_after_its_init_file_and_echoes_it() {
    let init = support::init_file("script", &format!("{}\n$x = 7\n", support::ASSEMBLE_FAVA));
    let run = support::run_with_init(&init, "assert_eq!($x, 7)\n");
    assert_eq!(run.status, Some(0), "{}", run.stderr);
    assert!(
        run.stdout.starts_with("> $fava = Fava::new("),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout.contains("> $x = 7\n7\n> assert_eq!($x, 7)\n7\n"),
        "{}",
        run.stdout
    );
}

#[test]
fn a_failing_init_file_exits_1_before_the_script_is_read() {
    let init = support::init_file("script-fails", "$a = 1\n$b = $nobody\n");
    let run = support::run_with_init(&init, "$a\n");
    assert_eq!(run.status, Some(1), "{}", run.stdout);
    assert!(
        run.stderr
            .ends_with("-script-fails.fava line 2: `$nobody` is not bound\n"),
        "{}",
        run.stderr
    );
    assert!(!run.stdout.contains("> $a\n"), "{}", run.stdout);
}

#[test]
fn a_missing_init_file_is_a_usage_error() {
    let run = support::run_with_init(std::path::Path::new("/nowhere/init.fava"), "");
    assert_eq!(run.status, Some(2));
    assert!(
        run.stderr.starts_with("error: /nowhere/init.fava: "),
        "{}",
        run.stderr
    );
}

#[test]
fn an_init_file_runs_before_the_first_prompt() {
    pty::an_init_file_runs_before_the_first_prompt(&binary());
}

#[test]
fn a_failing_init_file_leaves_the_prompt() {
    pty::a_failing_init_file_leaves_the_prompt(&binary());
}

#[test]
fn control_d_ends_the_session() {
    pty::control_d_ends_the_session(&binary());
}
