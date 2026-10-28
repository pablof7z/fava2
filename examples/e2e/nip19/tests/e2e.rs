use std::path::{Path, PathBuf};

#[path = "scenarios.rs"]
mod scenarios;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_nip19"))
}

fn script(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts")
        .join(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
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
