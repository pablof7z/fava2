//! NIP-04: AES-256-CBC under the ECDH x coordinate, text `base64(ciphertext)?iv=base64(iv)`.

use aes::Aes256;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use fava_signer::SignerError;

type Encryptor = cbc::Encryptor<Aes256>;
type Decryptor = cbc::Decryptor<Aes256>;

/// Encrypts `plaintext` under the shared x coordinate with the given IV.
pub(crate) fn encrypt(shared_x: &[u8; 32], iv: [u8; 16], plaintext: &str) -> String {
    let ciphertext = Encryptor::new(shared_x.into(), &iv.into())
        .encrypt_padded_vec::<Pkcs7>(plaintext.as_bytes());
    format!("{}?iv={}", STANDARD.encode(ciphertext), STANDARD.encode(iv))
}

/// Decrypts a NIP-04 text under the shared x coordinate.
pub(crate) fn decrypt(shared_x: &[u8; 32], text: &str) -> Result<String, SignerError> {
    let bad = || SignerError::new("not a NIP-04 ciphertext");
    let (ciphertext, iv) = text.split_once("?iv=").ok_or_else(bad)?;
    let ciphertext = STANDARD.decode(ciphertext).map_err(|_| bad())?;
    let iv: [u8; 16] = STANDARD
        .decode(iv)
        .map_err(|_| bad())?
        .try_into()
        .map_err(|_| bad())?;
    let plaintext = Decryptor::new(shared_x.into(), &iv.into())
        .decrypt_padded_vec::<Pkcs7>(&ciphertext)
        .map_err(|_| SignerError::new("NIP-04 decryption failed"))?;
    String::from_utf8(plaintext).map_err(|_| SignerError::new("NIP-04 plaintext is not UTF-8"))
}
