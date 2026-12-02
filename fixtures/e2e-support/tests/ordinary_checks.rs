//! Registers shared ordinary-fixture lifetime checks.

use std::path::PathBuf;
use std::process::Command;

fn runfile(path: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("TEST_SRCDIR").expect("Bazel runfiles directory"))
        .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
        .join(path)
}

fn ordinary_relay() -> PathBuf {
    runfile(env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE"))
}

fn temporary() -> PathBuf {
    std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

fn assert_success(status: std::process::ExitStatus, check: &str) {
    assert!(status.success(), "{check} failed: {status}");
}

#[test]
fn supervised_ordinary_fixture_lifetime_checks_pass() {
    let temporary = temporary();
    let supervisor = runfile("fixtures/e2e-support/live/check-supervisor-lifetime.py");
    assert_success(
        Command::new("python3")
            .arg(supervisor)
            .arg(ordinary_relay())
            .env("TMPDIR", &temporary)
            .status()
            .expect("run the shared supervisor-lifetime check"),
        "supervisor lifetime check",
    );

    let fixture = runfile("fixtures/e2e-support/live/check-fixture-lifetime.sh");
    assert_success(
        Command::new("bash")
            .arg(fixture)
            .arg(ordinary_relay())
            .env("TMPDIR", temporary)
            .status()
            .expect("run the shared fixture-lifetime check"),
        "fixture lifetime check",
    );
}

#[test]
fn standalone_ordinary_relay_command_checks_pass() {
    assert_success(
        Command::new("python3")
            .arg(runfile(
                "fixtures/e2e-support/live/check-ordinary-command.py",
            ))
            .arg(ordinary_relay())
            .status()
            .expect("run the standalone ordinary-relay command check"),
        "standalone ordinary-relay command check",
    );
}
