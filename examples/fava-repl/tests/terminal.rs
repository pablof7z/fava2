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
fn a_script_runs_after_its_init_file_and_shows_nothing_of_it() {
    let init = support::init_file("script", &format!("{}\n$x = 7\n", support::ASSEMBLE_FAVA));
    let run = support::run_with_init(&init, "assert_eq!($x, 7)\n");
    assert_eq!(run.status, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, "> assert_eq!($x, 7)\n7\n");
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
fn a_file_argument_runs_as_a_script_when_output_is_not_a_terminal() {
    let file = support::init_file(
        "file-argument",
        &format!(
            "# a comment\n{}\n$x = 7\nassert_eq!($x, 7)\n",
            support::ASSEMBLE_FAVA
        ),
    );
    // Standard input is ignored: the file is the input, and the result is what piping it gives.
    let run = support::run_file(&file, "assert_eq!(1, 2)\n");
    let piped = support::run(&std::fs::read_to_string(&file).unwrap());
    assert_eq!(run.status, Some(0), "{}", run.stderr);
    assert!(run.stderr.is_empty(), "{}", run.stderr);
    assert!(
        run.stdout.ends_with("> assert_eq!($x, 7)\n7\n"),
        "{}",
        run.stdout
    );
    assert_eq!(run.stdout, piped.stdout);
    // The first failing statement ends the run with status 1, as for a piped script.
    let failing = support::init_file("file-argument-fails", "$a = 1\n$b = $nobody\n$c = 3\n");
    let run = support::run_file(&failing, "");
    assert_eq!(run.status, Some(1), "{}", run.stdout);
    assert!(
        run.stderr.contains("line 2: `$nobody` is not bound"),
        "{}",
        run.stderr
    );
    assert!(!run.stdout.contains("$c = 3"), "{}", run.stdout);
}

#[test]
fn a_missing_file_argument_is_a_usage_error() {
    let run = support::run_file(std::path::Path::new("/nowhere/session.fava"), "");
    assert_eq!(run.status, Some(2));
    assert!(
        run.stderr.starts_with("error: /nowhere/session.fava: "),
        "{}",
        run.stderr
    );
}

#[test]
fn a_file_argument_runs_as_typed_lines_at_a_terminal() {
    pty::a_file_argument_runs_as_typed_lines_at_a_terminal(&binary());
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
fn keys_that_arrive_together_are_drawn_once() {
    pty::keys_that_arrive_together_are_drawn_once(&binary());
}

#[test]
fn control_d_ends_the_session() {
    pty::control_d_ends_the_session(&binary());
}
