use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava_encryption_store::EncryptionStore;
use fava_encryption_store_fs::FsEncryptionStore;
use fava_primitives::PublicKey;
use sha2::{Digest, Sha256};

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

/// Unique temporary directory path that is not created upfront and is removed on drop.
#[derive(Debug)]
struct TempDir(PathBuf);

impl TempDir {
    fn unique() -> Self {
        let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "fava-encryption-store-fs-bdd-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Scenario state: owned temp directory, active store handle, and latest lookup outcome.
#[derive(Debug, Default, World)]
struct W {
    root: Option<TempDir>,
    store: Option<FsEncryptionStore>,
    last_lookup: Option<Option<String>>,
}

impl W {
    fn root_path(&self) -> &Path {
        self.root
            .as_ref()
            .expect("initialize a filesystem encryption store first")
            .path()
    }

    fn store(&self) -> &FsEncryptionStore {
        self.store
            .as_ref()
            .expect("initialize a filesystem encryption store first")
    }
}

/// Deterministic public key for scenario actor names.
fn key(name: &str) -> PublicKey {
    let byte = match name {
        "alice" => 1,
        "bob" => 2,
        "carol" => 3,
        "dave" => 4,
        other => panic!("unknown key name {other}"),
    };
    PublicKey::from_byte_array([byte; 32])
}

/// Expected `<hash>.raw` filename for `(reader, peer, ciphertext)`.
fn expected_filename(reader: PublicKey, peer: PublicKey, ciphertext: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(reader.as_bytes());
    hash.update(peer.as_bytes());
    hash.update(ciphertext.as_bytes());
    let digest: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{digest}.raw")
}

fn docstring(step: &Step) -> &str {
    step.docstring
        .as_deref()
        .expect("the step needs a docstring")
}

#[given("a fresh filesystem encryption store at an uncreated directory")]
fn fresh_store(w: &mut W) {
    let root = TempDir::unique();
    w.store = Some(FsEncryptionStore::new(root.path()));
    w.root = Some(root);
    w.last_lookup = None;
}

#[when(expr = "{word} records plaintext {string} for peer {word} and ciphertext {string}")]
fn record_plaintext(
    w: &mut W,
    reader: String,
    plaintext: String,
    peer: String,
    ciphertext: String,
) {
    w.store()
        .record(key(&reader), key(&peer), &ciphertext, &plaintext);
}

#[when(expr = "{word} records plaintext for peer {word} and ciphertext {string}")]
fn record_plaintext_docstring(
    w: &mut W,
    reader: String,
    peer: String,
    ciphertext: String,
    step: &Step,
) {
    w.store()
        .record(key(&reader), key(&peer), &ciphertext, docstring(step));
}

#[when("the filesystem encryption store is reopened at the same directory")]
fn reopen_store(w: &mut W) {
    w.store = None;
    w.store = Some(FsEncryptionStore::new(w.root_path()));
}

#[when(expr = "{word} looks up ciphertext {string} for peer {word}")]
fn lookup_ciphertext(w: &mut W, reader: String, ciphertext: String, peer: String) {
    w.last_lookup = Some(w.store().plaintext(key(&reader), key(&peer), &ciphertext));
}

#[then("the lookup misses")]
fn lookup_misses(w: &mut W) {
    let result = w.last_lookup.as_ref().expect("perform a lookup first");
    assert_eq!(result, &None);
}

#[then(expr = "the lookup returns {string}")]
fn lookup_returns(w: &mut W, expected: String) {
    let result = w.last_lookup.as_ref().expect("perform a lookup first");
    assert_eq!(result.as_deref(), Some(expected.as_str()));
}

#[then("the lookup returns")]
fn lookup_returns_docstring(w: &mut W, step: &Step) {
    let result = w.last_lookup.as_ref().expect("perform a lookup first");
    assert_eq!(result.as_deref(), Some(docstring(step)));
}

#[then("the store directory does not exist")]
fn store_directory_missing(w: &mut W) {
    assert!(
        !w.root_path().exists(),
        "directory {} should not exist before first record",
        w.root_path().display()
    );
}

#[then(
    expr = "the store directory holds {int} raw file matching the entry for {word}, {word}, and {string} with contents {string}"
)]
fn store_directory_has_raw_file(
    w: &mut W,
    count: usize,
    reader: String,
    peer: String,
    ciphertext: String,
    expected_contents: String,
) {
    let entries: Vec<String> = std::fs::read_dir(w.root_path())
        .expect("store directory should exist after record")
        .map(|entry| {
            entry
                .expect("readable directory entry")
                .file_name()
                .into_string()
                .expect("UTF-8 filename")
        })
        .collect();
    let expected = expected_filename(key(&reader), key(&peer), &ciphertext);
    assert_eq!(entries.len(), count);
    assert_eq!(entries, vec![expected.clone()]);
    let on_disk =
        std::fs::read_to_string(w.root_path().join(expected)).expect("readable .raw payload file");
    assert_eq!(on_disk, expected_contents);
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
