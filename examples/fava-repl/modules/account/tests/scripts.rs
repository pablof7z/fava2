#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn accounts_script_passes() {
    support::checked_in("account", "accounts.txt");
}

#[test]
fn events_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "account", "events.txt", &["relay={relay}"]);
}

#[test]
fn publish_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "account", "publish.txt", &["relay={relay}"]);
}
