use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

#[test]
fn groups_script_runs_against_the_simple_groups_fixture() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let app = runfile("examples/e2e/simple-groups/simple-groups");
    let script = std::fs::read_to_string(runfile("examples/e2e/simple-groups/scripts/groups.txt"))
        .expect("read scripts/groups.txt");
    let ordinary_relay = runfile(env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE"));
    let group_relay = runfile(env!("FAVA_E2E_GROUP_RELAY_RUNFILE"));
    let verifier = runfile(env!("FAVA_E2E_NIP01_WIRE_RUNFILE"));
    let temporary = std::env::var("TEST_TMPDIR").expect("Bazel writable test directory");
    let mut child = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(app)
        .env("TMPDIR", &temporary)
        .env("FAVA_E2E_PROFILE", "simple-groups")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay)
        .env("FAVA_E2E_GROUP_RELAY_BIN", group_relay)
        .env("FAVA_E2E_NIP01_WIRE_BIN", verifier)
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
        "the groups script failed: {}\nstdout: {}\nstderr: {}",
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
