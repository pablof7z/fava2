#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn progress_script_runs_against_the_publication_progress_fixture() {
    support::against_the_fixture(
        "publication-progress",
        "publication-progress",
        &["accept={accept}", "refuse={refuse}", "indexer={indexer}"],
    );
}

#[test]
fn requiring_acceptance_reports_the_relay_refusal() {
    let run = support::fixture_run(
        "publication-progress",
        r#"run!("plain")
run!("alice")
$post = EventBuilder::new().kind(1).set_content("Relay acceptance")
$progress = $fava.publication($fava.publish($post).only_on_relays([$accept, $refuse]).start())
wait!($progress.snapshot().finished() == true)
$progress.snapshot().require_accepted($accept)
$progress.snapshot().require_accepted($refuse)
"#,
        &["accept={accept}", "refuse={refuse}"],
        None,
    );
    assert_eq!(run.status, Some(1), "{}", run.stderr);
    assert!(run.stdout.is_empty(), "{}", run.stdout);
    assert!(
        run.stderr
            .lines()
            .any(|line| line.starts_with("line 7: ws://127.0.0.1:")
                && line.ends_with(": refused: refused by owned fixture")),
        "{}",
        run.stderr,
    );
}
