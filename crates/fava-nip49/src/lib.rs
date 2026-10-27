#![doc = include_str!("../README.md")]

use std::fmt;

use bech32::{Bech32, Hrp, primitives::decode::CheckedHrpstring};
use chacha20poly1305::{
    Key, KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use unicode_normalization::UnicodeNormalization;

const PREFIX: &str = "ncryptsec";
const VERSION: u8 = 2;
const SCRYPT_R: u32 = 8;
const SCRYPT_P: u32 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const CIPHERTEXT_LEN: usize = KEY_LEN + 16;
const PAYLOAD_LEN: usize = 1 + 1 + SALT_LEN + NONCE_LEN + 1 + CIPHERTEXT_LEN;

/// What the encrypting application knows about how the private key was handled, as defined by
/// NIP-49. The value is stored in the `ncryptsec` and authenticated with the ciphertext.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum KeySecurity {
    /// The key is known to have been handled insecurely.
    Insecure = 0,
    /// The key is not known to have been handled insecurely.
    NotKnownInsecure = 1,
    /// The application does not track how the key was handled.
    Untracked = 2,
}

/// Why a private key could not be encrypted or an `ncryptsec` could not be decrypted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(&'static str);

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for Error {}

/// Encrypts `private_key` with `password` as an `ncryptsec` Bech32 string.
///
/// The scrypt work factor is `2^log_n`. Every call draws a fresh salt and nonce from the
/// operating system.
pub fn encrypt(
    private_key: [u8; 32],
    password: &str,
    log_n: u8,
    key_security: KeySecurity,
) -> Result<String, Error> {
    let mut salt = [0u8; SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut salt).map_err(|_| Error("operating system entropy is unavailable"))?;
    getrandom::fill(&mut nonce).map_err(|_| Error("operating system entropy is unavailable"))?;
    encrypt_with(private_key, password, log_n, key_security, salt, nonce)
}

/// Decrypts an `ncryptsec` string with `password` and returns the 32 private key bytes.
///
/// The stored key security byte is authenticated as stored. For a well-formed `ncryptsec`, a
/// wrong password or an altered salt, nonce, key security byte, ciphertext or tag fails with one
/// authentication error; malformed encoding, an unsupported version and invalid scrypt
/// parameters fail separately.
pub fn decrypt(ncryptsec: &str, password: &str) -> Result<[u8; 32], Error> {
    let checked = CheckedHrpstring::new::<Bech32>(ncryptsec)
        .map_err(|_| Error("ncryptsec has invalid Bech32 encoding or checksum"))?;
    checked
        .validate_segwit_padding()
        .map_err(|_| Error("ncryptsec has invalid Bech32 padding"))?;
    if !checked.hrp().as_str().eq_ignore_ascii_case(PREFIX) {
        return Err(Error("text is not an ncryptsec"));
    }
    let payload: Vec<u8> = checked.byte_iter().collect();
    if payload.len() != PAYLOAD_LEN {
        return Err(Error("ncryptsec payload is not 91 bytes"));
    }
    if payload[0] != VERSION {
        return Err(Error("ncryptsec version is not 2"));
    }
    let log_n = payload[1];
    let salt = &payload[2..2 + SALT_LEN];
    let nonce = &payload[2 + SALT_LEN..2 + SALT_LEN + NONCE_LEN];
    let security = payload[2 + SALT_LEN + NONCE_LEN];
    let ciphertext = &payload[3 + SALT_LEN + NONCE_LEN..];

    let key = derive_key(password, salt, log_n)?;
    let plaintext = XChaCha20Poly1305::new(&Key::from(key))
        .decrypt(
            &XNonce::from(
                <[u8; NONCE_LEN]>::try_from(nonce).expect("nonce slice is NONCE_LEN bytes"),
            ),
            Payload {
                msg: ciphertext,
                aad: &[security],
            },
        )
        .map_err(|_| Error("password is wrong or ncryptsec was modified"))?;
    plaintext
        .try_into()
        .map_err(|_| Error("decrypted private key is not 32 bytes"))
}

fn encrypt_with(
    private_key: [u8; 32],
    password: &str,
    log_n: u8,
    key_security: KeySecurity,
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
) -> Result<String, Error> {
    let security = key_security as u8;
    let key = derive_key(password, &salt, log_n)?;
    let ciphertext = XChaCha20Poly1305::new(&Key::from(key))
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &private_key,
                aad: &[security],
            },
        )
        .map_err(|_| Error("private key could not be encrypted"))?;

    let mut payload = Vec::with_capacity(PAYLOAD_LEN);
    payload.extend_from_slice(&[VERSION, log_n]);
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(&nonce);
    payload.push(security);
    payload.extend_from_slice(&ciphertext);
    let prefix = Hrp::parse(PREFIX).expect("ncryptsec is a valid Bech32 prefix");
    bech32::encode::<Bech32>(prefix, &payload).map_err(|_| Error("ncryptsec could not be encoded"))
}

fn derive_key(password: &str, salt: &[u8], log_n: u8) -> Result<[u8; KEY_LEN], Error> {
    let params = scrypt::Params::new(log_n, SCRYPT_R, SCRYPT_P)
        .map_err(|_| Error("scrypt parameters are invalid"))?;
    let password: String = password.nfkc().collect();
    let mut key = [0u8; KEY_LEN];
    scrypt::scrypt(password.as_bytes(), salt, &params, &mut key)
        .map_err(|_| Error("scrypt parameters are invalid"))?;
    Ok(key)
}

#[cfg(test)]
mod tests;
