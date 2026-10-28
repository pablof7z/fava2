use std::io::Write;
use std::process::{Command, Stdio};

fn run_script(name: &str) {
    let runner = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/e2e-support/live/run-supervised.py"
    );
    let ordinary_relay = std::env::var_os("FAVA_E2E_ORDINARY_RELAY_BIN")
        .expect("FAVA_E2E_ORDINARY_RELAY_BIN must name the declared ordinary relay executable");
    let script = std::fs::read_to_string(format!("{}/scripts/{name}", env!("CARGO_MANIFEST_DIR")))
        .expect("read the script");
    let mut child = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(env!("CARGO_BIN_EXE_relay-query-routing-explorer"))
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
