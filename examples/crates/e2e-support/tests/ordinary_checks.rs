//! Registers shared ordinary-fixture lifetime checks.

use std::path::PathBuf;
use std::process::Command;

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

fn temporary() -> PathBuf {
    std::env::var_os("TEST_TMPDIR")
        .or_else(|| std::env::var_os("CARGO_TARGET_TMPDIR"))
        .map_or_else(std::env::temp_dir, PathBuf::from)
}

fn assert_success(status: std::process::ExitStatus, check: &str) {
    assert!(status.success(), "{check} failed: {status}");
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
