use bech32::{Bech32, Bech32m, Hrp, primitives::decode::CheckedHrpstring};
use fava_signer_local::LocalSigner;

use super::*;

const OFFICIAL_NCRYPTSEC: &str = "ncryptsec1qgg9947rlpvqu76pj5ecreduf9jxhselq2nae2kghhvd5g7dgjtcxfqtd67p9m0w57lspw8gsq6yphnm8623nsl8xn9j4jdzz84zm3frztj3z7s35vpzmqf6ksu8r89qk5z2zxfmu5gv8th8wclt0h4p";
const OFFICIAL_PRIVATE_KEY: &str =
    "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683";
const OFFICIAL_PASSWORD: &str = "nostr";
const FAST_LOG_N: u8 = 4;

fn private_key(hex: &str) -> [u8; 32] {
    let mut bytes = [0u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).unwrap();
    }
    bytes
}

fn payload_of(ncryptsec: &str) -> Vec<u8> {
    let checked = CheckedHrpstring::new::<Bech32>(ncryptsec).unwrap();
    checked.byte_iter().collect()
}

fn text_of(payload: &[u8]) -> String {
    bech32::encode::<Bech32>(Hrp::parse("ncryptsec").unwrap(), payload).unwrap()
}

fn fast_ncryptsec(key: [u8; 32], password: &str) -> String {
    encrypt(key, password, FAST_LOG_N, KeySecurity::Untracked).unwrap()
}

#[test]
fn the_official_vector_decrypts() {
    assert_eq!(
        decrypt(OFFICIAL_NCRYPTSEC, OFFICIAL_PASSWORD).unwrap(),
        private_key(OFFICIAL_PRIVATE_KEY)
    );
}

#[test]
fn the_prefix_is_case_insensitive() {
    assert_eq!(
        decrypt(&OFFICIAL_NCRYPTSEC.to_uppercase(), OFFICIAL_PASSWORD).unwrap(),
        private_key(OFFICIAL_PRIVATE_KEY)
    );
}

#[test]
fn the_official_normalization_equivalents_derive_the_same_key() {
    let unnormalized = "\u{212B}\u{2126}\u{1E9B}\u{0323}";
    let normalized = "\u{00C5}\u{03A9}\u{1E69}";
    let key = private_key(OFFICIAL_PRIVATE_KEY);
    let ncryptsec = fast_ncryptsec(key, unnormalized);

    assert_eq!(decrypt(&ncryptsec, normalized).unwrap(), key);
    assert_eq!(decrypt(&ncryptsec, unnormalized).unwrap(), key);
}

#[test]
fn deterministic_encryption_reproduces_the_official_vector() {
    let payload = payload_of(OFFICIAL_NCRYPTSEC);
    let security = match payload[2 + SALT_LEN + NONCE_LEN] {
        0 => KeySecurity::Insecure,
        1 => KeySecurity::NotKnownInsecure,
        2 => KeySecurity::Untracked,
        other => panic!("unexpected security byte {other}"),
    };

    let ncryptsec = encrypt_with(
        private_key(OFFICIAL_PRIVATE_KEY),
        OFFICIAL_PASSWORD,
        payload[1],
        security,
        payload[2..2 + SALT_LEN].try_into().unwrap(),
        payload[2 + SALT_LEN..2 + SALT_LEN + NONCE_LEN]
            .try_into()
            .unwrap(),
    )
    .unwrap();

    assert_eq!(ncryptsec, OFFICIAL_NCRYPTSEC);
}

#[test]
fn encryption_writes_the_version_2_layout() {
    let payload = payload_of(&encrypt([7; 32], "pw", FAST_LOG_N, KeySecurity::Insecure).unwrap());

    assert_eq!(payload.len(), 91);
    assert_eq!(payload[0], 2);
    assert_eq!(payload[1], FAST_LOG_N);
    assert_eq!(payload[2 + SALT_LEN + NONCE_LEN], 0);
}

#[test]
fn each_encryption_uses_a_fresh_salt_and_nonce() {
    let first = payload_of(&fast_ncryptsec([7; 32], "pw"));
    let second = payload_of(&fast_ncryptsec([7; 32], "pw"));

    assert_ne!(first[2..2 + SALT_LEN], second[2..2 + SALT_LEN]);
    assert_ne!(
        first[2 + SALT_LEN..2 + SALT_LEN + NONCE_LEN],
        second[2 + SALT_LEN..2 + SALT_LEN + NONCE_LEN]
    );
}

#[test]
fn raw_32_byte_values_round_trip() {
    for key in [[0u8; 32], [0xff; 32], [0x5a; 32]] {
        assert_eq!(decrypt(&fast_ncryptsec(key, "pw"), "pw").unwrap(), key);
    }
}

#[test]
fn the_three_key_security_values_are_stored_and_authenticated() {
    for (security, byte) in [
        (KeySecurity::Insecure, 0u8),
        (KeySecurity::NotKnownInsecure, 1),
        (KeySecurity::Untracked, 2),
    ] {
        let ncryptsec = encrypt([9; 32], "pw", FAST_LOG_N, security).unwrap();
        let payload = payload_of(&ncryptsec);

        assert_eq!(payload[2 + SALT_LEN + NONCE_LEN], byte);
        assert_eq!(decrypt(&ncryptsec, "pw").unwrap(), [9; 32]);
    }
}

#[test]
fn a_wrong_password_fails_authentication() {
    let ncryptsec = fast_ncryptsec([3; 32], "right");

    assert_eq!(
        decrypt(&ncryptsec, "wrong"),
        Err(Error("password is wrong or ncryptsec was modified"))
    );
}

#[test]
fn modified_salt_nonce_ciphertext_or_tag_fails_authentication() {
    let payload = payload_of(&fast_ncryptsec([3; 32], "pw"));
    let authentication_error = Err(Error("password is wrong or ncryptsec was modified"));

    for index in [2, 2 + SALT_LEN, 3 + SALT_LEN + NONCE_LEN, PAYLOAD_LEN - 1] {
        let mut tampered = payload.clone();
        tampered[index] ^= 1;
        assert_eq!(decrypt(&text_of(&tampered), "pw"), authentication_error);
    }
}

#[test]
fn a_modified_security_byte_fails_authentication() {
    let mut payload =
        payload_of(&encrypt([3; 32], "pw", FAST_LOG_N, KeySecurity::Insecure).unwrap());
    payload[2 + SALT_LEN + NONCE_LEN] = 1;

    assert_eq!(
        decrypt(&text_of(&payload), "pw"),
        Err(Error("password is wrong or ncryptsec was modified"))
    );
}

#[test]
fn an_unknown_security_byte_decrypts_when_it_authenticates() {
    let key = [4u8; 32];
    let salt = [1u8; SALT_LEN];
    let nonce = [2u8; NONCE_LEN];
    let derived = derive_key("pw", &salt, FAST_LOG_N).unwrap();
    let ciphertext = XChaCha20Poly1305::new(&derived.into())
        .encrypt(
            (&nonce).into(),
            Payload {
                msg: &key,
                aad: &[200],
            },
        )
        .unwrap();
    let mut payload = vec![VERSION, FAST_LOG_N];
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(&nonce);
    payload.push(200);
    payload.extend_from_slice(&ciphertext);

    assert_eq!(decrypt(&text_of(&payload), "pw").unwrap(), key);
}

#[test]
fn invalid_scrypt_parameters_are_refused_in_both_directions() {
    assert_eq!(
        encrypt([1; 32], "pw", 64, KeySecurity::Untracked),
        Err(Error("scrypt parameters are invalid"))
    );
    assert_eq!(
        encrypt([1; 32], "pw", 255, KeySecurity::Untracked),
        Err(Error("scrypt parameters are invalid"))
    );

    let mut payload = payload_of(&fast_ncryptsec([1; 32], "pw"));
    payload[1] = 64;
    assert_eq!(
        decrypt(&text_of(&payload), "pw"),
        Err(Error("scrypt parameters are invalid"))
    );
}

#[test]
fn malformed_text_is_refused() {
    let valid = fast_ncryptsec([1; 32], "pw");
    let mut bad_checksum = valid.clone();
    bad_checksum.pop();
    bad_checksum.push(if valid.ends_with('q') { 'p' } else { 'q' });
    let mixed_case = format!("N{}", &valid[1..]);

    assert!(decrypt("", "pw").is_err());
    assert!(decrypt("not bech32", "pw").is_err());
    assert!(decrypt(&bad_checksum, "pw").is_err());
    assert!(decrypt(&mixed_case, "pw").is_err());
}

#[test]
fn bech32m_is_refused() {
    let payload = payload_of(&fast_ncryptsec([1; 32], "pw"));
    let bech32m = bech32::encode::<Bech32m>(Hrp::parse("ncryptsec").unwrap(), &payload).unwrap();

    assert!(decrypt(&bech32m, "pw").is_err());
}

/// Original Bech32 checksum (BIP-173), so a test can build text the encoder would not produce.
fn bech32_text(data: &[u8]) -> String {
    const CHARSET: &[u8] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
    fn polymod(values: &[u8]) -> u32 {
        let generator = [0x3b6a57b2, 0x26508e6d, 0x1ea119fa, 0x3d4233dd, 0x2a1462b3];
        let mut check = 1u32;
        for value in values {
            let top = check >> 25;
            check = (check & 0x1ffffff) << 5 ^ u32::from(*value);
            for (bit, generator) in generator.iter().enumerate() {
                if (top >> bit) & 1 == 1 {
                    check ^= generator;
                }
            }
        }
        check
    }
    let mut values: Vec<u8> = b"ncryptsec".iter().map(|c| c >> 5).collect();
    values.push(0);
    values.extend(b"ncryptsec".iter().map(|c| c & 31));
    values.extend_from_slice(data);
    values.extend_from_slice(&[0; 6]);
    let checksum = polymod(&values) ^ 1;
    let mut text = String::from("ncryptsec1");
    for value in data {
        text.push(char::from(CHARSET[usize::from(*value)]));
    }
    for index in 0..6 {
        text.push(char::from(
            CHARSET[((checksum >> (5 * (5 - index))) & 31) as usize],
        ));
    }
    text
}

fn groups_of_five(payload: &[u8]) -> Vec<u8> {
    let bits: Vec<u8> = payload
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |bit| (byte >> bit) & 1))
        .collect();
    bits.chunks(5)
        .map(|chunk| {
            let mut group = 0u8;
            for index in 0..5 {
                group = group << 1 | chunk.get(index).copied().unwrap_or(0);
            }
            group
        })
        .collect()
}

#[test]
fn non_canonical_padding_is_refused() {
    let payload = payload_of(&fast_ncryptsec([1; 32], "pw"));
    let mut groups = groups_of_five(&payload);

    assert_eq!(bech32_text(&groups), text_of(&payload));
    assert!(decrypt(&bech32_text(&groups), "pw").is_ok());
    *groups.last_mut().unwrap() |= 1;
    assert!(decrypt(&bech32_text(&groups), "pw").is_err());
}

#[test]
fn a_wrong_prefix_length_or_version_is_refused() {
    let payload = payload_of(&fast_ncryptsec([1; 32], "pw"));
    let wrong_prefix = bech32::encode::<Bech32>(Hrp::parse("nsec").unwrap(), &payload).unwrap();
    let mut short = payload.clone();
    short.pop();
    let mut long = payload.clone();
    long.push(0);
    let mut version_1 = payload.clone();
    version_1[0] = 1;
    let mut version_3 = payload;
    version_3[0] = 3;

    assert_eq!(
        decrypt(&wrong_prefix, "pw"),
        Err(Error("text is not an ncryptsec"))
    );
    assert_eq!(
        decrypt(&text_of(&short), "pw"),
        Err(Error("ncryptsec payload is not 91 bytes"))
    );
    assert_eq!(
        decrypt(&text_of(&long), "pw"),
        Err(Error("ncryptsec payload is not 91 bytes"))
    );
    assert_eq!(
        decrypt(&text_of(&version_1), "pw"),
        Err(Error("ncryptsec version is not 2"))
    );
    assert_eq!(
        decrypt(&text_of(&version_3), "pw"),
        Err(Error("ncryptsec version is not 2"))
    );
}

#[test]
fn a_local_signer_key_is_exported_and_imported_through_ncryptsec() {
    let signer = LocalSigner::generate();
    let ncryptsec = fast_ncryptsec(signer.private_key_bytes(), "pw");

    let imported = LocalSigner::from_private_key_bytes(decrypt(&ncryptsec, "pw").unwrap()).unwrap();

    assert_eq!(imported.private_key_bytes(), signer.private_key_bytes());
}
