#[path = "../../../tests/support.rs"]
mod support;

#[test]
fn nip42_auth_showcase_runs_end_to_end() {
    // Strip terminal-only `/expand` directives so the full showcase runs headlessly against its
    // own disposable scripted NIP-42 relays. Real terminal rendering and keyboard actions are
    // verified by `nip42_auth_terminal`.
    let script: String = support::script("nip42-auth")
        .lines()
        .filter(|line| !line.starts_with('/'))
        .map(|line| format!("{line}\n"))
        .collect();
    let run = support::run(&script);
    support::assert_script(&run, "nip42-auth", &script);
}
