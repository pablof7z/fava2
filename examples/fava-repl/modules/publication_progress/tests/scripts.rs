#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn progress_script_runs_against_the_publication_progress_fixture() {
    support::against_the_fixture(
        "publication-progress",
        "publication_progress",
        "progress.txt",
        &["accept={accept}", "refuse={refuse}", "indexer={indexer}"],
    );
}
