#![cfg(unix)]
use std::path::PathBuf;

#[path = "pty.rs"]
mod pty;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_relay-query-routing-explorer"))
}

fn launcher() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/e2e-support/live/run-local-relay.sh"
    ))
}

fn relay() -> PathBuf {
    PathBuf::from(
        std::env::var_os("FAVA_E2E_ORDINARY_RELAY_BIN")
            .expect("FAVA_E2E_ORDINARY_RELAY_BIN must name the declared ordinary relay executable"),
    )
}

#[test]
fn the_pool_and_a_relay_are_drawn_as_cards() {
    pty::the_pool_and_a_relay_are_drawn_as_cards(&binary(), &launcher(), &relay());
}
