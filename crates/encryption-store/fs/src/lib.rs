//! Decrypted payloads as files in one directory.
#![doc = include_str!("../README.md")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fava_encryption_store::EncryptionStore;
use fava_primitives::PublicKey;
use sha2::{Digest, Sha256};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Keeps each decrypted payload as `<directory>/<hash>.raw`, the hash being the lowercase hex
/// SHA-256 of the reader's key bytes, the peer's key bytes and the ciphertext's UTF-8 bytes.
#[derive(Clone, Debug)]
pub struct FsEncryptionStore {
    directory: PathBuf,
}

impl FsEncryptionStore {
    /// A store in `directory`, created on the first record.
    ///
    /// # Arguments
    ///
    /// * `directory` - where the `.raw` files go
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    fn path(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str) -> PathBuf {
        let mut hash = Sha256::new();
        hash.update(reader.as_bytes());
        hash.update(peer.as_bytes());
        hash.update(ciphertext.as_bytes());
        let name: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        self.directory.join(format!("{name}.raw"))
    }
}

impl EncryptionStore for FsEncryptionStore {
    fn plaintext(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str) -> Option<String> {
        std::fs::read_to_string(self.path(reader, peer, ciphertext)).ok()
    }

    /// Writes a temporary file and renames it into place, so a reader never sees half a payload.
    fn record(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str, plaintext: &str) {
        let path = self.path(reader, peer, ciphertext);
        let _ = write(&self.directory, &path, plaintext);
    }
}

fn write(directory: &Path, path: &Path, plaintext: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let partial = path.with_extension(format!(
        "{}.{}.partial",
        std::process::id(),
        TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed),
    ));
    let mut file = std::fs::File::create_new(&partial)?;
    let written = file.write_all(plaintext.as_bytes());
    drop(file);
    let result = written.and_then(|()| std::fs::rename(&partial, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

#[cfg(test)]
mod tests;
