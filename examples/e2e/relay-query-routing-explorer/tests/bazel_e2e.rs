use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn run_script(name: &str) {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/relay-query-routing-explorer/relay-query-routing-explorer");
    let script = std::fs::read_to_string(runfile(&format!(
        "examples/e2e/relay-query-routing-explorer/scripts/{name}"
    )))
    .expect("read the script");
    let ordinary_relay = runfile(env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE"));
    let temporary = std::env::var("TEST_TMPDIR").expect("Bazel writable test directory");
    let mut child = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(app)
        .env("TMPDIR", &temporary)
        .env("FAVA_E2E_PROFILE", "ordinary")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the shared E2E launcher");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(script.as_bytes())
        .expect("write the script");
    let output = child.wait_with_output().expect("wait for the launcher");
    assert!(
        output.status.success(),
        "{name} failed: {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("stdout is text");
    for line in script
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
    {
        assert!(
            stdout.contains(&format!("> {line}\n")),
            "`{line}` did not run"
        );
    }
}

#[test]
fn query_script_runs_against_the_ordinary_fixture() {
    run_script("query.txt");
}

#[test]
fn subscribe_script_runs_against_the_ordinary_fixture() {
    run_script("subscribe.txt");
}

#[test]
fn routing_script_runs_against_the_ordinary_fixture() {
    run_script("routing.txt");
}

#[test]
fn relays_script_runs_against_the_ordinary_fixture() {
    run_script("relays.txt");
}
