//! `LocalSigner::from_private_key_bytes` with an `ncryptsec1` key, driven through a real terminal.
#![cfg(unix)]
use std::path::Path;

use fava_nip19::{Nip19, encode};
use fava_nip49::{KeySecurity, encrypt};
use fava_signer::Signer;
use fava_signer_local::LocalSigner;
use rexpect::session::PtySession;

const KEY: [u8; 32] = [7; 32];
const PASSWORD: &str = "pässword-секрет";
const CURSOR_QUERY: &str = "\x1b[6n";

fn public_key() -> String {
    LocalSigner::from_private_key_bytes(KEY)
        .unwrap()
        .public_key()
        .to_hex()
}

fn ncryptsec() -> String {
    ncryptsec_for(PASSWORD)
}

fn ncryptsec_for(password: &str) -> String {
    encrypt(KEY, password, 4, KeySecurity::Untracked).unwrap()
}

fn literal(text: &str) -> String {
    let mut pattern = String::new();
    for character in text.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(character) {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern
}

/// Reads until `text` and returns what came before it. The line editor asks the terminal where the
/// cursor is; like a terminal, this answers each report request it passes.
fn expect(terminal: &mut PtySession, text: &str) -> String {
    let pattern = format!("{}|{}", literal(CURSOR_QUERY), literal(text));
    let mut before = String::new();
    loop {
        let (skipped, matched) = terminal.exp_regex(&pattern).unwrap();
        before.push_str(&skipped);
        if matched != CURSOR_QUERY {
            return before;
        }
        terminal.send("\x1b[1;1R").unwrap();
        terminal.flush().unwrap();
    }
}

fn start(binary: &Path) -> PtySession {
    let mut terminal = rexpect::spawn(binary.to_str().unwrap(), Some(20_000)).unwrap();
    expect(&mut terminal, "> ");
    terminal
}

/// A terminal sends carriage return for Enter.
fn enter(terminal: &mut PtySession, text: &str) {
    terminal.send(text).unwrap();
    terminal.send("\r").unwrap();
    terminal.flush().unwrap();
}

fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}

/// The call that imports `key`, which a password-protected key asks a password for.
fn import(key: &str) -> String {
    format!("fava_signer_local::LocalSigner::from_private_key_bytes(\"{key}\")")
}

pub fn import_masks_the_password(binary: &Path) {
    let mut terminal = start(binary);
    enter(&mut terminal, &import(&ncryptsec()));
    expect(&mut terminal, "Password: ");
    terminal.send(PASSWORD).unwrap();
    terminal.flush().unwrap();
    let before_stars = expect(&mut terminal, &"*".repeat(PASSWORD.chars().count()));
    assert!(!before_stars.contains(PASSWORD));
    terminal.send("\r").unwrap();
    terminal.flush().unwrap();
    let before_account = expect(&mut terminal, &quoted(&public_key()));
    assert!(!before_account.contains(PASSWORD));

    // Up recalls the command line, never the password.
    expect(&mut terminal, "> ");
    terminal.send("\x1b[A").unwrap();
    terminal.flush().unwrap();
    let recalled = expect(&mut terminal, "from_private_key_bytes(\"ncryptsec1");
    assert!(!recalled.contains(PASSWORD));
    terminal.send_control('c').unwrap();
    // Cancelling the recalled edit draws a fresh prompt; only then is the next line typed.
    expect(&mut terminal, "> ");

    // Ordinary line entry works after the password prompt.
    enter(&mut terminal, "$fava.default().account()");
    expect(&mut terminal, "null");
}

pub fn cancelling_returns_the_error(binary: &Path) {
    let mut terminal = start(binary);
    enter(&mut terminal, &import(&ncryptsec()));
    expect(&mut terminal, "Password: ");
    terminal.send("ab").unwrap();
    terminal.send_control('c').unwrap();
    expect(&mut terminal, "password entry cancelled");
    expect(&mut terminal, "> ");
    enter(&mut terminal, "$fava.default().account()");
    expect(&mut terminal, "null");
}

pub fn a_wrong_password_returns_the_error(binary: &Path) {
    let mut terminal = start(binary);
    enter(&mut terminal, &import(&ncryptsec()));
    expect(&mut terminal, "Password: ");
    terminal.send("wrong").unwrap();
    terminal.send("\r").unwrap();
    terminal.flush().unwrap();
    expect(&mut terminal, "password is wrong or ncryptsec was modified");
    expect(&mut terminal, "> ");
    enter(&mut terminal, "$fava.default().account()");
    expect(&mut terminal, "null");
}

/// Decryption succeeds only if spaces, `$name` and quotes arrive exactly as typed.
pub fn a_password_is_taken_verbatim(binary: &Path) {
    const VERBATIM: &str = "  $name \"q\" 'r'  ";
    let mut terminal = start(binary);
    enter(&mut terminal, &import(&ncryptsec_for(VERBATIM)));
    expect(&mut terminal, "Password: ");
    terminal.send(VERBATIM).unwrap();
    terminal.send("\r").unwrap();
    terminal.flush().unwrap();
    expect(&mut terminal, &quoted(&public_key()));
}

pub fn hex_and_nsec_keys_ask_for_no_password(binary: &Path) {
    let hex: String = KEY.iter().map(|byte| format!("{byte:02x}")).collect();
    let nsec = encode(&Nip19::Nsec(KEY)).unwrap();
    for key in [hex, nsec] {
        let mut terminal = start(binary);
        enter(&mut terminal, &import(&key));
        let before_account = expect(&mut terminal, &quoted(&public_key()));
        assert!(!before_account.contains("Password"));
    }
}
