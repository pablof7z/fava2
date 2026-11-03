//! What every showcase's tests share: where the `fava-repl` binary, a showcase's scripts and the
//! relay fixture are under Cargo and under Bazel, and running a script and checking that every
//! statement ran.
#![allow(dead_code)] // Each test crate uses a different subset.
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Under Bazel, a file of the repository among the test's runfiles; under Cargo, in the checkout.
pub fn repository_file(path: &str) -> PathBuf {
    match std::env::var_os("TEST_SRCDIR") {
        Some(runfiles) => PathBuf::from(runfiles)
            .join(std::env::var("TEST_WORKSPACE").expect("Bazel workspace name"))
            .join(path),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path),
    }
}

/// The `fava-repl` binary.
pub fn binary() -> PathBuf {
    match option_env!("CARGO_BIN_EXE_fava-repl") {
        Some(path) if std::env::var_os("TEST_SRCDIR").is_none() => PathBuf::from(path),
        _ => repository_file("examples/fava-repl/fava-repl"),
    }
}

/// The text of `modules/<showcase>/scripts/<name>`.
pub fn script(showcase: &str, name: &str) -> String {
    let path = repository_file(&format!(
        "examples/fava-repl/modules/{showcase}/scripts/{name}"
    ));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

/// A launcher or relay script of the shared fixture.
pub fn fixture_file(name: &str) -> PathBuf {
    repository_file(&format!("examples/crates/e2e-support/live/{name}"))
}

/// The ordinary relay executable: Bazel's runfile, else `FAVA_TEST_RELAY_BIN`, which
/// `tools/cargow` sets.
pub fn ordinary_relay() -> PathBuf {
    match option_env!("FAVA_E2E_ORDINARY_RELAY_RUNFILE") {
        Some(runfile) if std::env::var_os("TEST_SRCDIR").is_some() => repository_file(runfile),
        _ => PathBuf::from(
            std::env::var_os("FAVA_TEST_RELAY_BIN")
                .expect("FAVA_TEST_RELAY_BIN must name the declared ordinary relay executable"),
        ),
    }
}

/// A directory the test may write in.
pub fn temporary() -> PathBuf {
    std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// A config directory of its own for the run, empty: pass it as `XDG_CONFIG_HOME` to every
/// `fava-repl` a test starts, so a user's config file never reaches a test.
pub fn config_home() -> String {
    let dir = temporary().join(format!("fava-repl-config-home-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create the empty config directory");
    dir.to_string_lossy().into_owned()
}

pub struct Run {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

fn finish(mut command: Command, script: &str) -> Run {
    let mut child = command
        .env("XDG_CONFIG_HOME", config_home())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the program");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(script.as_bytes())
        .expect("write the script");
    let output = child.wait_with_output().expect("wait for the program");
    Run {
        status: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("stdout is text"),
        stderr: String::from_utf8(output.stderr).expect("stderr is text"),
    }
}

/// The arguments that give a run no init file, so a user's never reaches a test.
pub const NO_INIT: [&str; 2] = ["-c", "/dev/null"];

/// Runs the script on the binary, with no relay.
pub fn run(script: &str) -> Run {
    let mut command = Command::new(binary());
    command.args(NO_INIT);
    finish(command, script)
}

/// Runs the script on the binary after the init file `init`.
pub fn run_with_init(init: &std::path::Path, script: &str) -> Run {
    let mut command = Command::new(binary());
    command.arg("-c").arg(init);
    finish(command, script)
}

/// Requires success, every statement echoed, no comment echoed and nothing on stderr.
pub fn assert_script(run: &Run, name: &str, script: &str) {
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
            "{name}: statement did not run: {line}"
        );
    }
    assert!(!run.stdout.contains("> #"));
    assert!(run.stderr.is_empty(), "{}", run.stderr);
}

/// Runs a showcase's script with no relay and checks it.
pub fn checked_in(showcase: &str, name: &str) -> Run {
    let script = script(showcase, name);
    let run = run(&script);
    assert_script(&run, name, &script);
    run
}

/// Runs a showcase's script under the shared launcher's fixture `profile`, binding each of `vars`
/// (`name=text`) with `--var`, and checks it. The launcher fills the `{name}` placeholders of a
/// var with the address of the profile's fixture of that name, so the run is
/// `run-supervised.py --profile P --relay-bin R -- fava-repl --var relay={relay}`.
pub fn against_the_fixture(profile: &str, showcase: &str, name: &str, vars: &[&str]) -> Run {
    let script = script(showcase, name);
    let mut command = Command::new("python3");
    command
        .arg(fixture_file("run-supervised.py"))
        .args(["--profile", profile])
        .arg("--relay-bin")
        .arg(ordinary_relay())
        .arg("--")
        .arg(binary())
        .args(NO_INIT);
    for var in vars {
        command.args(["--var", var]);
    }
    command.env("TMPDIR", temporary());
    let run = finish(command, &script);
    assert_script(&run, name, &script);
    run
}

/// The statement that gives a script a `$fava` over an in-memory cache, for scripts that run
/// with no init file.
pub const ASSEMBLE_FAVA: &str = "$fava = Fava::new(MemoryPublicationStore::new(), EventStore::new(MemoryStoreBackend::new(1000)), WebSocketTransport::new())";

/// An init file of its own for one run, with `text`: pass it as `-c <path>`.
pub fn init_file(name: &str, text: &str) -> PathBuf {
    let path = temporary().join(format!("fava-repl-{}-{name}.fava", std::process::id()));
    std::fs::write(&path, text).expect("write the init file");
    path
}

/// The `--var` text that gives a script an event cache file of its own for one run:
/// `cache=<path>`, which the script opens with `SqliteStoreBackend::open($cache)`.
pub fn cache_var(name: &str) -> String {
    let path = temporary().join(format!("fava-repl-{}-{name}.db", std::process::id()));
    format!("cache={}", path.display())
}
