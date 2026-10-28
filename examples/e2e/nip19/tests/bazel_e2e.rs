use std::path::{Path, PathBuf};

#[path = "scenarios.rs"]
mod scenarios;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn binary() -> PathBuf {
    runfile("examples/e2e/nip19/nip19")
}

fn script(name: &str) -> String {
    let path = runfile("examples/e2e/nip19/scripts").join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", Path::new(&path).display()))
}

#[test]
fn events_encode_to_the_references_they_should() {
    scenarios::events_encode_to_the_references_they_should(&binary(), &script("events.txt"));
}

#[test]
fn published_text_decodes_and_bad_text_fails() {
    scenarios::published_text_decodes_and_bad_text_fails(&binary(), &script("decode.txt"));
}

#[test]
fn help_shows_the_bindings() {
    scenarios::help_shows_the_bindings(&binary());
}

#[test]
fn a_failing_script_reports_its_line() {
    scenarios::a_failing_script_reports_its_line(&binary());
}
