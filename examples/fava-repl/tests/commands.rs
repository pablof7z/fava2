//! `run!` on the `fava-repl` binary: the bundled commands and
//! `new-profile` publishing kind 0 events that a second client reads back from a relay
//! (`docs/specs/e2e-apps.md`, A113).
mod support;

/// The assemble line of a `$fava` over an in-memory cache whose app router names `$relay`.
const ASSEMBLE_ROUTED: &str = "$fava = Fava::new(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new()), [AppRouter::build([$relay])])";

#[test]
fn the_bundled_print_command_reads_the_callers_variables_at_each_call() {
    let script = "$hello = \"world\"
run!(\"print\", \"bob\")
$hello = \"nicer bob\"
$full = run!(\"print\", \"sam\")
assert_eq!($full, \"hello nicer bob, sam\")
";
    // No user configuration: only the bundled command can answer.
    let config = support::config_dir("print-bundled");
    let run = support::run_with_config(&config, script);
    support::assert_script(&run, "print", script);
    assert!(
        run.stdout
            .contains("> run!(\"print\", \"bob\")\n\"hello world, bob\"\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("> $full = run!(\"print\", \"sam\")\n\"hello nicer bob, sam\"\n"),
        "{}",
        run.stdout
    );
}

#[test]
fn new_profile_publishes_two_kind_0_events_a_second_client_reads_and_returns_the_signer() {
    let config = support::config_dir("new-profile");
    let script = format!(
        r#"{ASSEMBLE_ROUTED}
$reader = Fava::new(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), FavaRelayPools::builder(WebSocketTransport::new()), [])
$alice = run!("new-profile", {{ name: "alice" }})
$bob = run!("new-profile", {{ name: "bob" }})
assert_ne!($alice.public_key, $bob.public_key)
$alice_pk = $alice.public_key()
$bob_pk = $bob.public_key()
assert_eq!($fava.current_pubkey(), null)
$alice_profile = $reader.subscribe({{ kinds: 0, authors: $alice_pk }}).only_on_relays([$relay]).start()
$bob_profile = $reader.subscribe({{ kinds: 0, authors: $bob_pk }}).only_on_relays([$relay]).start()
wait!($alice_profile.event_count == 1)
wait!($bob_profile.event_count == 1)
assert_eq!($alice_profile.events.0.pubkey, $alice_pk)
assert_eq!($bob_profile.events.0.pubkey, $bob_pk)
assert_eq!($alice_profile.events.0.content, "{{\"name\":\"alice\"}}")
assert_eq!($bob_profile.events.0.content, "{{\"name\":\"bob\"}}")
$post = $alice.sign(EventBuilder::new().kind(1).set_content("posted by alice"))
$posted = $fava.publish($post).only_on_relays([$relay]).start()
$post_back = $reader.subscribe({{ ids: $post.id }}).only_on_relays([$relay]).start()
wait!($post_back.event_count == 1)
assert_eq!($post_back.events.0.pubkey, $alice_pk)
assert_eq!($post_back.events.0.content, "posted by alice")
"#
    );
    // `$reader` is a second client: its own cache, which only a relay can fill.
    let run = support::fixture_run("ordinary", &script, &["relay={relay}"], Some(&config));
    support::assert_script(&run, "new-profile", &script);
}
