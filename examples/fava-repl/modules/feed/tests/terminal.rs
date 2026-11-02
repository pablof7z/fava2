#![cfg(unix)]
mod pty;
#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn a_feed_is_a_chip_and_a_card_that_loads_older() {
    pty::a_feed_is_a_chip_and_a_card_that_loads_older(
        &support::binary(),
        &support::fixture_file("run-local-relay.sh"),
        &support::ordinary_relay(),
    );
}

#[test]
fn a_card_lists_its_relays_and_holds_new_arrivals_back() {
    pty::a_card_lists_its_relays_and_holds_new_arrivals_back(
        &support::binary(),
        &support::fixture_file("run-local-relay.sh"),
        &support::ordinary_relay(),
    );
}
