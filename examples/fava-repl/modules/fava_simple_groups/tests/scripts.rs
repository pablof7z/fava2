#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn handle_content_and_metadata_run_against_an_ordinary_relay() {
    let fixtures = "examples/fava-repl/showcase/simple-groups-content/fixtures";
    let metadata = format!(
        "metadata_file={}",
        support::repository_file(&format!("{fixtures}/metadata.json")).display()
    );
    let content = format!(
        "content_file={}",
        support::repository_file(&format!("{fixtures}/content.json")).display()
    );
    let thread = format!(
        "thread_file={}",
        support::repository_file(&format!("{fixtures}/thread.json")).display()
    );
    support::against_the_fixture(
        "ordinary",
        "simple-groups-content",
        &["relay={relay}", &metadata, &content, &thread],
    );
}

#[test]
fn multi_group_management_and_private_lists_run_through_native_operations() {
    let metadata = format!(
        "metadata_file={}",
        support::repository_file(
            "examples/fava-repl/showcase/simple-groups-content/fixtures/metadata.json"
        )
        .display()
    );
    support::against_the_fixture(
        "ordinary",
        "simple-groups-management",
        &["relay={relay}", "fallback={fallback}", &metadata],
    );
}
