//! Assertions shared by the Cargo and Bazel tests: what the binary does with a script.
#![allow(dead_code)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Run {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Pipes `script` to the binary, as a shell redirect would.
pub fn run(binary: &Path, script: &str, env: &[(&str, &str)]) -> Run {
    let mut child = Command::new(binary)
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the account app");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(script.as_bytes())
        .expect("write the script");
    let output = child.wait_with_output().expect("wait for the account app");
    Run {
        status: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("stdout is text"),
        stderr: String::from_utf8(output.stderr).expect("stderr is text"),
    }
}

/// A checked-in script passes and echoes every command line.
pub fn checked_in(binary: &Path, name: &str, script: &str) {
    let run = run(binary, script, &[]);
    assert_eq!(run.status, Some(0), "{name}: {}", run.stderr);
    for line in script
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        assert!(
            run.stdout.contains(&format!("> {line}\n")),
            "{name}: `{line}` is not echoed"
        );
    }
    assert!(
        !run.stdout.contains("> #"),
        "{name}: a comment is echoed as a command"
    );
    assert_eq!(run.stderr, "", "{name}");
}

/// Piped input is a script: each command line is echoed and each result is JSON.
pub fn results_are_json(binary: &Path) {
    let run = run(binary, "$bob = /key generate\n$l = /account list\n", &[]);
    assert_eq!(run.status, Some(0), "{}", run.stderr);
    assert!(
        run.stdout
            .contains("> $bob = /key generate\n{\"public_key\":\"npub1")
    );
    assert!(run.stdout.contains("\"secret_key\":\"nsec1"));
    assert!(
        run.stdout
            .contains("{\"revision\":0,\"current\":null,\"accounts\":[]}")
    );
}

fn fails_at(binary: &Path, script: &str, line: usize, names: &[&str]) -> Run {
    let run = run(binary, script, &[]);
    assert_eq!(run.status, Some(1), "{script}: {}", run.stdout);
    assert!(
        run.stderr.starts_with(&format!("line {line}: ")),
        "{script}: {}",
        run.stderr
    );
    for name in names {
        assert!(run.stderr.contains(name), "{script}: {}", run.stderr);
    }
    run
}

/// Each failure ends the run with status 1 and names its line.
pub fn failures_end_the_script(binary: &Path) {
    fails_at(
        binary,
        "/account select $carol.public_key\n",
        1,
        &["$carol"],
    );
    fails_at(
        binary,
        "$bob = /key generate\n/account add $bob\n",
        2,
        &["$bob", "record"],
    );
    fails_at(binary, "/account select\n", 1, &["public_key"]);
    fails_at(binary, "/account sign hi\n", 1, &["kind"]);
    fails_at(binary, "/expect-failure /account list\n", 1, &[]);
    fails_at(binary, "/account changed 99\n", 1, &["99"]);
    fails_at(
        binary,
        "$carol = /key generate\n/account select $carol.public_key\n",
        2,
        &["UnknownAccount"],
    );
    fails_at(
        binary,
        "/account clear-current\n/account sign hi --kind 1\n",
        2,
        &["NoCurrentAccount"],
    );
    fails_at(
        binary,
        "$carol = /key generate\n/account add $carol.public_key\n/account sign hi --kind 1 --as $carol.public_key\n",
        3,
        &["SignerUnavailable"],
    );
    fails_at(binary, "/event read\n", 1, &["kind"]);
    fails_at(
        binary,
        "/event publish hi --kind 1 --relay ws://127.0.0.1:1\n",
        1,
        &["NoCurrentAccount"],
    );
    fails_at(
        binary,
        "$carol = /key generate\n/account add $carol.public_key\n/event publish hi --kind 1 --as $carol.public_key --relay ws://127.0.0.1:1\n",
        3,
        &["NoSigner"],
    );
    fails_at(
        binary,
        "/event publish-signed 0000000000000000000000000000000000000000000000000000000000000000 --relay ws://127.0.0.1:1\n",
        1,
        &["no signed event"],
    );
    fails_at(
        binary,
        "$bob = /key generate\n/account add-signer $bob.secret_key\n/account select $bob.public_key\n/event publish Bob --kind 0\n",
        4,
        &["relay"],
    );
    let run = fails_at(
        binary,
        "/expect 1 2\n$never = /key generate\n",
        1,
        &["expected 2, got 1"],
    );
    assert!(
        !run.stdout.contains("$never"),
        "a line after the failure ran: {}",
        run.stdout
    );
}

/// Environment values are read by name, and an unset one is named.
pub fn environment_values_are_read_by_name(binary: &Path) {
    let set = run(
        binary,
        "/expect $env.SOME_VALUE hello\n",
        &[("SOME_VALUE", "hello")],
    );
    assert_eq!(set.status, Some(0), "{}", set.stderr);
    let unset = run(binary, "/expect $env.NOT_SET x\n", &[]);
    assert_eq!(unset.status, Some(1));
    assert!(unset.stderr.contains("NOT_SET"), "{}", unset.stderr);
}

/// Runs the script through the shared fixture supervisor against the ordinary relay and a
/// NIP-42 relay that accepts a valid AUTH (`ordinary-auth-accept`), and asserts it exits 0
/// with every command line echoed.
pub fn against_the_fixture(
    runner: &Path,
    binary: &Path,
    name: &str,
    script: &str,
    fixtures: &[(&str, &Path)],
    temporary: Option<&Path>,
) {
    let mut command = Command::new("python3");
    command
        .arg(runner)
        .arg("--")
        .arg(binary)
        .env("FAVA_E2E_PROFILE", "ordinary-auth-accept")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, path) in fixtures {
        command.env(name, path);
    }
    if let Some(temporary) = temporary {
        command.env("TMPDIR", temporary);
    }
    let mut child = command
        .spawn()
        .expect("start the shared account fixture lifecycle");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(script.as_bytes())
        .expect("write the script");
    let output = child.wait_with_output().expect("wait for the lifecycle");
    let run = Run {
        status: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("stdout is text"),
        stderr: String::from_utf8(output.stderr).expect("stderr is text"),
    };
    assert_eq!(
        run.status,
        Some(0),
        "{name} failed\nstdout: {}\nstderr: {}",
        run.stdout,
        run.stderr
    );
    for line in script
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        assert!(
            run.stdout.contains(&format!("> {line}\n")),
            "{name}: `{line}` is not echoed"
        );
    }
}
