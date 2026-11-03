#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn feed_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("feed");
    support::against_the_fixture(
        "ordinary",
        "feed",
        "feed.txt",
        &["relay={relay}", "fallback={fallback}", &cache],
    );
}

#[test]
fn relays_script_runs_against_the_feed_fixture() {
    let cache = support::cache_var("feed-relays");
    support::against_the_fixture(
        "feed",
        "feed",
        "relays.txt",
        &[
            "relay={relay}",
            "fallback={fallback}",
            "offline={offline}",
            "closing={closing}",
            "reversed={reversed}",
            "capped={capped}",
            &cache,
        ],
    );
}

#[test]
fn composition_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "feed", "composition.txt", &["relay={relay}"]);
}

#[test]
fn lists_script_runs_against_the_ordinary_fixture() {
    support::against_the_fixture("ordinary", "feed", "lists.txt", &["relay={relay}"]);
}

#[test]
fn following_script_runs_against_the_ordinary_fixture() {
    let cache = support::cache_var("feed-following");
    support::against_the_fixture(
        "ordinary",
        "feed",
        "following.txt",
        &["relay={relay}", &cache],
    );
}
