use std::path::{Path, PathBuf};

#[path = "scenarios.rs"]
mod scenarios;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn binary() -> PathBuf {
    runfile("examples/e2e/event-builder/event-builder")
}

fn script(name: &str) -> String {
    let path = runfile("examples/e2e/event-builder/scripts").join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", Path::new(&path).display()))
}

#[test]
fn signed_events_verify() {
    scenarios::signed_events_verify(&binary(), &script("objects.txt"));
}

#[test]
fn drafts_script_passes() {
    scenarios::drafts_script_passes(&binary(), &script("drafts.txt"));
}

#[test]
fn tagging_a_draft_adds_the_builders_rows() {
    scenarios::tagging_a_draft_adds_the_builders_rows(&binary(), &script("tagging.txt"));
}

#[test]
fn replying_to_events_yields_nip10_tags() {
    scenarios::replying_to_events_yields_nip10_tags(&binary(), &script("reply.txt"));
}

#[test]
fn replying_to_other_kinds_yields_nip22_comments() {
    scenarios::replying_to_other_kinds_yields_nip22_comments(&binary(), &script("comment.txt"));
}

#[test]
fn built_events_fail_verification_by_name() {
    scenarios::built_events_fail_verification_by_name(&binary(), &script("tampering.txt"));
}

#[test]
fn help_shows_the_forms_and_the_bindings() {
    scenarios::help_shows_the_forms_and_the_bindings(&binary());
}

#[test]
fn a_failing_script_reports_its_line() {
    scenarios::a_failing_script_reports_its_line(&binary());
}
