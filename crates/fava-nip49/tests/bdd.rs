use cucumber::{World, given, then, when};
use fava_nip49::{Error as Nip49Error, KeySecurity, decrypt, encrypt};
use fava_signer_local::LocalSigner;

const OFFICIAL_NCRYPTSEC: &str = "ncryptsec1qgg9947rlpvqu76pj5ecreduf9jxhselq2nae2kghhvd5g7dgjtcxfqtd67p9m0w57lspw8gsq6yphnm8623nsl8xn9j4jdzz84zm3frztj3z7s35vpzmqf6ksu8r89qk5z2zxfmu5gv8th8wclt0h4p";
const UNNORMALIZED_PASSWORD: &str = "\u{212B}\u{2126}\u{1E9B}\u{0323}";
const NORMALIZED_PASSWORD: &str = "\u{00C5}\u{03A9}\u{1E69}";
const FAST_LOG_N: u8 = 4;

fn parse_hex_key(hex: &str) -> [u8; 32] {
    assert_eq!(hex.len(), 64, "private key hex must be 64 hex characters");
    let mut bytes = [0u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16)
            .expect("private key must be valid hex");
    }
    bytes
}

#[derive(Debug, Default, World)]
struct W {
    private_key: Option<[u8; 32]>,
    original_signer: Option<LocalSigner>,
    input_ncryptsec: Option<String>,
    encrypted: Option<Result<String, Nip49Error>>,
    decrypted: Option<Result<[u8; 32], Nip49Error>>,
    imported_signer: Option<Result<LocalSigner, String>>,
}

fn encrypted_text(w: &W) -> &str {
    w.encrypted
        .as_ref()
        .expect("encrypt a private key first")
        .as_deref()
        .expect("encryption should have succeeded")
}

#[given("the official NIP-49 ncryptsec test vector")]
fn official_vector(w: &mut W) {
    w.input_ncryptsec = Some(OFFICIAL_NCRYPTSEC.to_owned());
}

#[given(expr = "private key hex {string}")]
fn given_private_key(w: &mut W, hex: String) {
    w.private_key = Some(parse_hex_key(&hex));
}

#[given("a generated LocalSigner")]
fn given_generated_signer(w: &mut W) {
    w.original_signer = Some(LocalSigner::generate());
}

#[given(
    expr = "an existing ncryptsec for private key hex {string} encrypted with password {string}"
)]
fn given_existing_ncryptsec(w: &mut W, hex: String, password: String) {
    let key = parse_hex_key(&hex);
    let ncryptsec = encrypt(key, &password, FAST_LOG_N, KeySecurity::Untracked)
        .expect("fixture encryption succeeds");
    w.input_ncryptsec = Some(ncryptsec);
}

#[when(expr = "the private key is encrypted with password {string}")]
fn encrypt_private_key(w: &mut W, password: String) {
    let key = w.private_key.expect("define a private key first");
    w.encrypted = Some(encrypt(key, &password, FAST_LOG_N, KeySecurity::Untracked));
}

#[when("the private key is encrypted with the unnormalized NIP-49 password")]
fn encrypt_with_unnormalized_password(w: &mut W) {
    let key = w.private_key.expect("define a private key first");
    w.encrypted = Some(encrypt(
        key,
        UNNORMALIZED_PASSWORD,
        FAST_LOG_N,
        KeySecurity::Untracked,
    ));
}

#[when(expr = "the signer's private key is encrypted with password {string}")]
fn encrypt_signer_key(w: &mut W, password: String) {
    let signer = w
        .original_signer
        .as_ref()
        .expect("generate a LocalSigner first");
    w.encrypted = Some(encrypt(
        signer.private_key_bytes(),
        &password,
        FAST_LOG_N,
        KeySecurity::Untracked,
    ));
}

#[when(expr = "the ncryptsec is decrypted with password {string}")]
fn decrypt_input_ncryptsec(w: &mut W, password: String) {
    let ncryptsec = w
        .input_ncryptsec
        .as_deref()
        .expect("define an input ncryptsec first");
    w.decrypted = Some(decrypt(ncryptsec, &password));
}

#[when(expr = "the encrypted text is decrypted with password {string}")]
fn decrypt_encrypted_text(w: &mut W, password: String) {
    let ncryptsec = encrypted_text(w).to_owned();
    w.decrypted = Some(decrypt(&ncryptsec, &password));
}

#[when("the encrypted text is decrypted with the NFKC-normalized NIP-49 password")]
fn decrypt_with_normalized_password(w: &mut W) {
    let ncryptsec = encrypted_text(w).to_owned();
    w.decrypted = Some(decrypt(&ncryptsec, NORMALIZED_PASSWORD));
}

#[when(expr = "a LocalSigner is imported from the encrypted text with password {string}")]
fn import_signer_from_encrypted(w: &mut W, password: String) {
    let ncryptsec = encrypted_text(w).to_owned();
    w.imported_signer = Some(import_local_signer(&ncryptsec, &password));
}

#[when(expr = "a LocalSigner is imported from the ncryptsec with password {string}")]
fn import_signer_from_input(w: &mut W, password: String) {
    let ncryptsec = w
        .input_ncryptsec
        .as_deref()
        .expect("define an input ncryptsec first")
        .to_owned();
    w.imported_signer = Some(import_local_signer(&ncryptsec, &password));
}

fn import_local_signer(ncryptsec: &str, password: &str) -> Result<LocalSigner, String> {
    let bytes = decrypt(ncryptsec, password).map_err(|err| err.to_string())?;
    LocalSigner::try_from(bytes).map_err(|err| err.to_string())
}

#[then("encryption succeeds")]
fn encryption_succeeds(w: &mut W) {
    let result = w.encrypted.as_ref().expect("encrypt a private key first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then(expr = "the encrypted text starts with {string}")]
fn encrypted_starts_with(w: &mut W, prefix: String) {
    assert!(
        encrypted_text(w).starts_with(&prefix),
        "expected prefix {prefix:?}, got {:?}",
        encrypted_text(w)
    );
}

#[then("decryption succeeds")]
fn decryption_succeeds(w: &mut W) {
    let result = w.decrypted.as_ref().expect("decrypt an ncryptsec first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("decryption fails")]
fn decryption_fails(w: &mut W) {
    let result = w.decrypted.as_ref().expect("decrypt an ncryptsec first");
    assert!(result.is_err(), "expected Err, got {result:?}");
}

#[then(expr = "the decrypted private key matches hex {string}")]
fn decrypted_key_matches(w: &mut W, expected_hex: String) {
    let actual = w
        .decrypted
        .as_ref()
        .expect("decrypt an ncryptsec first")
        .as_ref()
        .expect("decryption should have succeeded");
    assert_eq!(*actual, parse_hex_key(&expected_hex));
}

#[then("signer import succeeds")]
fn signer_import_succeeds(w: &mut W) {
    let result = w
        .imported_signer
        .as_ref()
        .expect("import a LocalSigner first");
    assert!(result.is_ok(), "expected Ok, got {result:?}");
}

#[then("the imported signer has the same private key as the original signer")]
fn imported_signer_matches_original(w: &mut W) {
    let original = w
        .original_signer
        .as_ref()
        .expect("generate a LocalSigner first");
    let imported = w
        .imported_signer
        .as_ref()
        .expect("import a LocalSigner first")
        .as_ref()
        .expect("signer import should have succeeded");
    assert_eq!(imported.private_key_bytes(), original.private_key_bytes());
}

#[then(expr = "the imported signer's private key matches hex {string}")]
fn imported_signer_matches_hex(w: &mut W, expected_hex: String) {
    let imported = w
        .imported_signer
        .as_ref()
        .expect("import a LocalSigner first")
        .as_ref()
        .expect("signer import should have succeeded");
    assert_eq!(imported.private_key_bytes(), parse_hex_key(&expected_hex));
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
