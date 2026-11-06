#![cfg(unix)]
mod pty;
#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn a_subscription_is_a_chip_that_ends_on_drop() {
    pty::a_subscription_is_a_chip_that_ends_on_drop(
        &support::binary(),
        &support::fixture_file("run-local-relay.sh"),
        &support::ordinary_relay(),
    );
}
