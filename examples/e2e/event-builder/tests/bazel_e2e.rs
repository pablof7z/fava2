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
fn editing_script_passes() {
    scenarios::checked_in(&binary(), "editing.txt", &script("editing.txt"));
}

#[test]
fn appending_accounts_and_events_tags_the_draft() {
    scenarios::appending_accounts_and_events_tags_the_draft(&binary(), &script("tagging.txt"));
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
fn edited_events_are_detectably_invalid() {
    scenarios::edited_events_are_detectably_invalid(&binary(), &script("tampering.txt"));
}

#[test]
fn an_assignment_prints_what_was_assigned() {
    scenarios::an_assignment_prints_what_was_assigned(&binary());
}

#[test]
fn help_shows_event_sign_and_validate() {
    scenarios::help_shows_event_sign_and_validate(&binary());
}

#[test]
fn a_failing_script_reports_its_line() {
    scenarios::a_failing_script_reports_its_line(&binary());
}
