#![cfg(unix)]
use std::path::PathBuf;

#[path = "pty.rs"]
mod pty;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

#[test]
fn the_pool_and_a_relay_are_drawn_as_cards() {
    pty::the_pool_and_a_relay_are_drawn_as_cards(
        &runfile("examples/e2e/relay-query-routing-explorer/relay-query-routing-explorer"),
        &runfile("examples/crates/e2e-support/live/run-local-relay.sh"),
        &runfile(env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE")),
    );
}
