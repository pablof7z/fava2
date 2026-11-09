//! `run!` on the `fava-repl` binary: the bundled commands (`docs/specs/e2e-apps.md`, A118).
mod support;

#[test]
fn a_bundled_command_runs_with_no_user_configuration() {
    let script = "run!(\"plain\")
assert_eq!($fava.current_pubkey(), null)
";
    // No user configuration: only the bundled command can answer.
    let config = support::config_dir("bundled");
    let run = support::run_with_config(&config, script);
    support::assert_script(&run, "bundled", script);
}

#[test]
fn people_commands_log_in_through_fava() {
    let script = "run!(\"alice\")
assert_eq!($fava.current_pubkey(), $alice)
run!(\"bob\")
assert_eq!($fava.current_pubkey(), $bob)
run!(\"carol\")
assert_eq!($fava.current_pubkey(), $carol)
";
    let config = support::config_dir("people-commands");
    let init = support::repository_file("examples/fava-repl/init.fava");
    let run = support::run_with_init_and_config(&init, &config, script);
    support::assert_script(&run, "people-commands", script);
}

#[test]
fn net_commands_are_discovered_and_call_the_existing_network() {
    let script = "run!(\"net/offline\")
assert_eq!($net.online, false)
run!(\"net/online\")
assert_eq!($net.online, true)
";
    // An empty user configuration: both slash-named files must be bundled and found by `run!`.
    let config = support::config_dir("net-commands");
    let init = support::repository_file("examples/fava-repl/init.fava");
    let run = support::run_with_init_and_config(&init, &config, script);
    support::assert_script(&run, "net-commands", script);
}

#[test]
fn relay_keeps_a_bound_relay_and_fails_in_a_script_with_none() {
    let config = support::config_dir("relay");
    let bound = "run!(\"relay\")
assert_eq!($relay, \"ws://127.0.0.1:7777\")
";
    let run = support::fixture_run("ordinary", bound, &["relay=ws://127.0.0.1:7777"], Some(&config));
    support::assert_script(&run, "relay-bound", bound);
    let unbound = support::run_with_config(&config, "run!(\"relay\")\n");
    assert_ne!(unbound.status, Some(0));
    let output = format!("{}\n{}", unbound.stdout, unbound.stderr);
    assert!(output.contains("needs a person to answer"), "{output}");
}
