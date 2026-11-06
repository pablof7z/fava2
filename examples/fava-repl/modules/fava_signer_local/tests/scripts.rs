#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn accounts_script_passes() {
    support::checked_in("account-accounts");
}

#[test]
fn events_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "account-events", &["relay={relay}"]);
}

#[test]
fn publish_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "account-publish", &["relay={relay}"]);
}
