//! NIP-44 version 2: HKDF-derived keys, padded ChaCha20, HMAC-SHA256, base64 payload.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20::ChaCha20;
use chacha20::cipher::{KeyIvInit, StreamCipher};
use fava_signer::SignerError;
use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

const MIN_PLAINTEXT: usize = 1;
const MAX_PLAINTEXT: usize = 65535;

type HmacSha256 = Hmac<Sha256>;

/// The conversation key: HKDF-extract of the shared x coordinate with salt `nip44-v2`.
pub(crate) fn conversation_key(shared_x: &[u8; 32]) -> [u8; 32] {
    let (prk, _) = Hkdf::<Sha256>::extract(Some(b"nip44-v2"), shared_x);
    prk.into()
}

/// The per-message keys derived from a conversation key and a nonce.
pub(crate) struct MessageKeys {
    pub(crate) chacha_key: [u8; 32],
    pub(crate) chacha_nonce: [u8; 12],
    pub(crate) hmac_key: [u8; 32],
}

pub(crate) fn message_keys(conversation_key: &[u8; 32], nonce: &[u8; 32]) -> MessageKeys {
    let hkdf = Hkdf::<Sha256>::from_prk(conversation_key).expect("a 32-byte key is a valid PRK");
    let mut okm = [0u8; 76];
    hkdf.expand(nonce, &mut okm)
        .expect("76 bytes is within the HKDF limit");
    MessageKeys {
        chacha_key: okm[..32].try_into().expect("slice is 32 bytes"),
        chacha_nonce: okm[32..44].try_into().expect("slice is 12 bytes"),
        hmac_key: okm[44..].try_into().expect("slice is 32 bytes"),
    }
}

/// The padded length the NIP specifies for a plaintext of `length` bytes.
pub(crate) fn padded_len(length: usize) -> usize {
    if length <= 32 {
        return 32;
    }
    let next_power = (length - 1).next_power_of_two();
    let chunk = if next_power <= 256 {
        32
    } else {
        next_power / 8
    };
    chunk * ((length - 1) / chunk + 1)
}

fn mac(hmac_key: &[u8; 32], nonce: &[u8; 32], ciphertext: &[u8]) -> HmacSha256 {
    let mut mac = HmacSha256::new_from_slice(hmac_key).expect("HMAC takes any key length");
    mac.update(nonce);
    mac.update(ciphertext);
    mac
}

/// Encrypts `plaintext` into a payload with the given nonce.
pub(crate) fn encrypt(
    conversation_key: &[u8; 32],
    nonce: [u8; 32],
    plaintext: &str,
) -> Result<String, SignerError> {
    let bytes = plaintext.as_bytes();
    if !(MIN_PLAINTEXT..=MAX_PLAINTEXT).contains(&bytes.len()) {
        return Err(SignerError::new(
            "NIP-44 plaintext must be 1 to 65535 bytes",
        ));
    }
    let keys = message_keys(conversation_key, &nonce);
    let mut padded = Vec::with_capacity(2 + padded_len(bytes.len()));
    padded.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    padded.extend_from_slice(bytes);
    padded.resize(2 + padded_len(bytes.len()), 0);
    ChaCha20::new(&keys.chacha_key.into(), &keys.chacha_nonce.into()).apply_keystream(&mut padded);
    let tag = mac(&keys.hmac_key, &nonce, &padded).finalize().into_bytes();

    let mut payload = Vec::with_capacity(1 + 32 + padded.len() + 32);
    payload.push(2);
    payload.extend_from_slice(&nonce);
    payload.extend_from_slice(&padded);
    payload.extend_from_slice(&tag);
    Ok(STANDARD.encode(payload))
}

/// Decrypts a NIP-44 payload.
pub(crate) fn decrypt(conversation_key: &[u8; 32], payload: &str) -> Result<String, SignerError> {
    let invalid = |message: &str| SignerError::new(format!("invalid NIP-44 payload: {message}"));
    if payload.starts_with('#') {
        return Err(invalid("unknown encryption version"));
    }
    if !(132..=87472).contains(&payload.len()) {
        return Err(invalid("invalid length"));
    }
    let data = STANDARD
        .decode(payload)
        .map_err(|_| invalid("invalid base64"))?;
    if !(99..=65603).contains(&data.len()) {
        return Err(invalid("invalid length"));
    }
    if data[0] != 2 {
        return Err(invalid("unknown encryption version"));
    }
    let nonce: [u8; 32] = data[1..33].try_into().expect("slice is 32 bytes");
    let (ciphertext, tag) = data[33..].split_at(data.len() - 33 - 32);
    let keys = message_keys(conversation_key, &nonce);
    mac(&keys.hmac_key, &nonce, ciphertext)
        .verify_slice(tag)
        .map_err(|_| invalid("invalid MAC"))?;

    let mut padded = ciphertext.to_vec();
    ChaCha20::new(&keys.chacha_key.into(), &keys.chacha_nonce.into()).apply_keystream(&mut padded);
    let length = usize::from(u16::from_be_bytes([padded[0], padded[1]]));
    let body = &padded[2..];
    if length < MIN_PLAINTEXT || length > body.len() || body.len() != padded_len(length) {
        return Err(invalid("invalid padding"));
    }
    String::from_utf8(body[..length].to_vec()).map_err(|_| invalid("plaintext is not UTF-8"))
}
