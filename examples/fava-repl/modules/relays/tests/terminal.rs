#![cfg(unix)]
mod pty;
#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn the_pool_and_a_relay_are_chips_and_cards() {
    pty::the_pool_and_a_relay_are_chips_and_cards(
        &support::binary(),
        &support::fixture_file("run-local-relay.sh"),
        &support::ordinary_relay(),
    );
}
