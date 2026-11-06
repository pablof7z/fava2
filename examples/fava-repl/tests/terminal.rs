//! The REPL's startup arguments: an init file and a file argument run as scripts when the output
//! is not a terminal, and a missing file is a usage error.
mod support;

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
fn a_missing_init_file_is_a_usage_error() {
    let run = support::run_with_init(std::path::Path::new("/nowhere/init.fava"), "");
    assert_eq!(run.status, Some(2));
    assert!(
        run.stderr.starts_with("error: /nowhere/init.fava: "),
        "{}",
        run.stderr
    );
}
