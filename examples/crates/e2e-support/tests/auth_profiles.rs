//! Exercises every shared NIP-42 fixture profile on the real wire.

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

#[test]
fn each_nip42_profile_verifies_real_auth_on_the_wire() {
    let runner = runfile("examples/crates/e2e-support/live/run-supervised.py");
    let probe = runfile("examples/crates/e2e-support/live/verify-auth-profile.py");
    let verifier = verifier();
    let temporary = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    for profile in ["auth-accept", "auth-decline", "auth-refuse", "auth-silence"] {
        let status = Command::new("python3")
            .arg(&runner)
            .arg("--")
            .arg("python3")
            .arg(&probe)
            .env("TMPDIR", &temporary)
            .env("FAVA_E2E_PROFILE", profile)
            .env("FAVA_E2E_NIP01_WIRE_BIN", &verifier)
            .status()
            .expect("start the shared NIP-42 fixture launcher");
        assert!(
            status.success(),
            "{profile} fixture profile failed: {status}"
        );
    }

    let stale_probe = runfile("examples/crates/e2e-support/live/verify-auth-stale.py");
    let status = Command::new("python3")
        .arg(&runner)
        .arg("--")
        .arg("python3")
        .arg(&stale_probe)
        .env("TMPDIR", &temporary)
        .env("FAVA_E2E_PROFILE", "auth-stale")
        .env("FAVA_E2E_NIP01_WIRE_BIN", &verifier)
        .status()
        .expect("start the shared stale/reconnect fixture launcher");
    assert!(
        status.success(),
        "auth-stale fixture profile failed: {status}"
    );
}
