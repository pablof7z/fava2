use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn auth_script_runs_against_the_auth_matrix_fixture() {
    let runner = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/e2e-support/live/run-supervised.py"
    );
    let verifier = std::env::var_os("FAVA_E2E_NIP01_WIRE_BIN")
        .expect("FAVA_E2E_NIP01_WIRE_BIN must name the declared NIP-01 verifier executable");
    let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/auth.txt"))
        .expect("read scripts/auth.txt");
    let mut child = Command::new("python3")
        .arg(runner)
        .arg("--")
        .arg(env!("CARGO_BIN_EXE_relay-auth"))
        .env("FAVA_E2E_PROFILE", "auth-matrix")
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
        "the auth script failed: {}\nstdout: {}\nstderr: {}",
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
