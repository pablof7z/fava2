//! Shared process assertions for the current account REPL.
#![allow(dead_code)] // Cargo/Bazel unit and fixture harnesses use different subsets.
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Run {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

pub fn run(binary: &Path, script: &str, env: &[(&str, &str)]) -> Run {
    let mut child = Command::new(binary)
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    Run {
        status: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

fn assert_script(run: Run, name: &str, script: &str) {
    assert_eq!(
        run.status,
        Some(0),
        "{name}\n{}\n{}",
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
            "{name}: command did not run: {line}"
        );
    }
    assert!(!run.stdout.contains("> #"));
    assert!(run.stderr.is_empty(), "{}", run.stderr);
}

pub fn checked_in(binary: &Path, name: &str, script: &str) {
    assert_script(run(binary, script, &[]), name, script);
}

pub fn status_is_json(binary: &Path) {
    let run = run(binary, "/status\n", &[]);
    assert_eq!(run.status, Some(0), "{}", run.stderr);
    assert!(run.stdout.contains("{\"current\":null,\"accounts\":[]}"));
}

pub fn signing_without_an_account_fails(binary: &Path) {
    assert_eq!(run(binary, "/sign hi\n", &[]).status, Some(1));
}

pub fn against_the_fixture(
    runner: &Path,
    binary: &Path,
    name: &str,
    script: &str,
    ordinary: &Path,
    temporary: Option<&Path>,
) {
    let mut command = Command::new("python3");
    command
        .arg(runner)
        .arg("--")
        .arg(binary)
        .env("FAVA_E2E_PROFILE", "ordinary")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(path) = temporary {
        command.env("TMPDIR", path);
    }
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_script(
        Run {
            status: output.status.code(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        },
        name,
        script,
    );
}
