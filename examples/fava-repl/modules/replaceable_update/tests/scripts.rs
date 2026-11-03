#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn update_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture(
        "ordinary",
        "replaceable_update",
        "update.txt",
        &["relay={relay}"],
    );
}
