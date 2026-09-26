use std::path::PathBuf;

#[path = "scenarios.rs"]
mod scenarios;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn external_runfile(name: &str) -> PathBuf {
    let root = PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"));
    let matches = std::fs::read_dir(&root)
        .expect("read Bazel runfiles directory")
        .filter_map(Result::ok)
        .map(|entry| entry.path().join(name))
        .filter(|candidate| candidate.is_file())
        .collect::<Vec<_>>();
    assert_eq!(
        matches.len(),
        1,
        "expected exactly one declared runfile named {name}"
    );
    matches.into_iter().next().unwrap()
}

fn against_the_fixture(name: &str) {
    let script = std::fs::read_to_string(runfile(&format!("examples/e2e/account/scripts/{name}")))
        .unwrap_or_else(|error| panic!("read scripts/{name}: {error}"));
    let temporary = PathBuf::from(std::env::var("TEST_TMPDIR").expect("Bazel writable directory"));
    scenarios::against_the_fixture(
        &runfile("examples/crates/e2e-support/live/run-supervised.py"),
        &runfile("examples/e2e/account/account"),
        name,
        &script,
        &[
            (
                "FAVA_E2E_ORDINARY_RELAY_BIN",
                &external_runfile("nostr-rs-relay__bin"),
            ),
            (
                "FAVA_E2E_NIP01_WIRE_BIN",
                &runfile("examples/crates/e2e-support/nip01-wire"),
            ),
        ],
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

#[test]
fn auth_script_runs_against_the_authenticating_fixture() {
    against_the_fixture("auth.txt");
}
