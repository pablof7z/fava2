mod scenarios;
#[path = "../../../tests/support.rs"]
mod support;

use support::{binary, script};

#[test]
fn signed_events_verify() {
    scenarios::signed_events_verify(&binary(), &script("event-builder-objects"));
}

#[test]
fn drafts_script_passes() {
    scenarios::drafts_script_passes(&binary(), &script("event-builder-drafts"));
}

#[test]
fn tagging_a_draft_adds_the_builders_rows() {
    scenarios::tagging_a_draft_adds_the_builders_rows(&binary(), &script("event-builder-tagging"));
}

#[test]
fn replying_to_events_yields_nip10_tags() {
    scenarios::replying_to_events_yields_nip10_tags(&binary(), &script("event-builder-reply"));
}

#[test]
fn replying_to_other_kinds_yields_nip22_comments() {
    scenarios::replying_to_other_kinds_yields_nip22_comments(
        &binary(),
        &script("event-builder-comment"),
    );
}

#[test]
fn built_events_fail_verification_by_name() {
    scenarios::built_events_fail_verification_by_name(
        &binary(),
        &script("event-builder-tampering"),
    );
}

#[test]
fn help_shows_the_forms_and_the_bindings() {
    scenarios::help_shows_the_forms_and_the_bindings(&binary());
}

#[test]
fn a_failing_script_reports_its_line() {
    scenarios::a_failing_script_reports_its_line(&binary());
}
