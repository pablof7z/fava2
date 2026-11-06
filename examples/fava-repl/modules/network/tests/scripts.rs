#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn offline_first_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "offline-first", &["relay={relay}"]);
}
