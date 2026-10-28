mod scenarios;
#[path = "../../../tests/support.rs"]
mod support;

use support::binary;

fn script(name: &str) -> String {
    support::script("nip19", name)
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
