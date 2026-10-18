use std::path::PathBuf;
#[path = "scenarios.rs"]
mod scenarios;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").unwrap())
        .join(std::env::var("TEST_WORKSPACE").unwrap())
        .join(path)
}
fn against_the_fixture(name: &str) {
    let script =
        std::fs::read_to_string(runfile(&format!("examples/e2e/account/scripts/{name}"))).unwrap();
    let temporary = PathBuf::from(std::env::var("TEST_TMPDIR").unwrap());
    scenarios::against_the_fixture(
        &runfile("examples/crates/e2e-support/live/run-supervised.py"),
        &runfile("examples/e2e/account/account"),
        name,
        &script,
        &runfile(env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE")),
        Some(&temporary),
    );
}
#[test]
fn events_script_runs_against_the_ordinary_fixture() {
    against_the_fixture("events.txt");
}
#[test]
fn publish_script_runs_against_the_ordinary_fixture() {
    against_the_fixture("publish.txt");
}
