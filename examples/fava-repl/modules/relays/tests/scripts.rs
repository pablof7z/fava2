#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn relays_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("relays");
    support::against_the_fixture(
        "ordinary",
        "relays",
        "relays.txt",
        &["relay={relay}", &cache],
    );
}
