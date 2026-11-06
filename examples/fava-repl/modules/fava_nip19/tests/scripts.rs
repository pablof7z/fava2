mod scenarios;
#[path = "../../../tests/support.rs"]
mod support;

use support::{binary, script};

#[test]
fn events_encode_to_the_references_they_should() {
    scenarios::events_encode_to_the_references_they_should(&binary(), &script("nip19-events"));
}

#[test]
fn published_text_decodes_and_bad_text_fails() {
    scenarios::published_text_decodes_and_bad_text_fails(&binary(), &script("nip19-decode"));
}

#[test]
fn help_shows_the_bindings() {
    scenarios::help_shows_the_bindings(&binary());
}

#[test]
fn a_failing_script_reports_its_line() {
    scenarios::a_failing_script_reports_its_line(&binary());
}
