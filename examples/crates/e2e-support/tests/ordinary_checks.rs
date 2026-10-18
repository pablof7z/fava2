//! Registers shared ordinary-fixture lifetime and decline-audit checks.

use std::path::PathBuf;
use std::process::{Command, Output};

fn runfile(path: &str) -> PathBuf {
    std::env::var("TEST_SRCDIR")
        .ok()
        .zip(std::env::var("TEST_WORKSPACE").ok())
        .map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("live").join(
                    PathBuf::from(path)
                        .file_name()
                        .expect("shared fixture path must have a file name"),
                )
            },
            |(directory, workspace)| PathBuf::from(directory).join(workspace).join(path),
        )
}

fn ordinary_relay() -> PathBuf {
    if std::env::var_os("TEST_SRCDIR").is_some() {
        let Some(runfile_path) = option_env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE") else {
            panic!("Bazel must declare the ordinary relay runfile path");
        };
        return runfile(runfile_path);
    }
    PathBuf::from(
        std::env::var_os("FAVA_E2E_ORDINARY_RELAY_BIN")
            .expect("Cargo requires the prepared FAVA_E2E_ORDINARY_RELAY_BIN input"),
    )
}

fn verifier() -> PathBuf {
    if std::env::var_os("TEST_SRCDIR").is_some() {
        let Some(runfile_path) = option_env!("FAVA_E2E_NIP01_WIRE_RUNFILE") else {
            panic!("Bazel must declare the NIP-01 wire verifier runfile path");
        };
        return runfile(runfile_path);
    }
    let Some(artifact) = option_env!("CARGO_BIN_EXE_nip01_wire") else {
        panic!("Cargo must provide the NIP-01 wire verifier artifact");
    };
    PathBuf::from(artifact)
}

fn temporary() -> PathBuf {
    std::env::var_os("TEST_TMPDIR")
        .or_else(|| std::env::var_os("CARGO_TARGET_TMPDIR"))
        .map_or_else(std::env::temp_dir, PathBuf::from)
}

fn assert_success(status: std::process::ExitStatus, check: &str) {
    assert!(status.success(), "{check} failed: {status}");
}

fn combined_output(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn decline_audit(violate: bool) -> Output {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let probe = runfile("examples/crates/e2e-support/live/verify-ordinary-auth-decline.py");
    let mut command = Command::new("python3");
    command
        .arg(runner)
        .arg("--")
        .arg("python3")
        .arg(probe)
        .env("TMPDIR", temporary())
        .env("FAVA_E2E_PROFILE", "ordinary-auth-decline")
        .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay())
        .env("FAVA_E2E_NIP01_WIRE_BIN", verifier());
    if violate {
        command.arg("--violate");
    }
    command
        .output()
        .expect("start the shared ordinary-auth-decline fixture lifecycle")
}

#[test]
fn supervised_ordinary_fixture_lifetime_checks_pass() {
    let temporary = temporary();
    let supervisor = runfile("examples/crates/e2e-support/live/check-supervisor-lifetime.py");
    assert_success(
        Command::new("python3")
            .arg(supervisor)
            .env("TMPDIR", &temporary)
            .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay())
            .status()
            .expect("run the shared supervisor-lifetime check"),
        "supervisor lifetime check",
    );

    let fixture = runfile("examples/crates/e2e-support/live/check-fixture-lifetime.sh");
    assert_success(
        Command::new("bash")
            .arg(fixture)
            .env("TMPDIR", temporary)
            .env("FAVA_E2E_ORDINARY_RELAY_BIN", ordinary_relay())
            .status()
            .expect("run the shared fixture-lifetime check"),
        "fixture lifetime check",
    );
}

#[test]
fn ordinary_auth_decline_accepts_no_auth_and_rejects_auth() {
    let normal = decline_audit(false);
    let normal_output = combined_output(&normal);
    assert!(
        normal.status.success(),
        "ordinary-auth-decline no-AUTH check failed: output={normal_output}",
    );

    let violation = decline_audit(true);
    let output = combined_output(&violation);
    assert!(
        violation.status.code() == Some(1)
            && output.contains("ordinary-auth-decline received AUTH"),
        "ordinary-auth-decline AUTH violation was not rejected: status={} output={output}",
        violation.status,
    );
}
