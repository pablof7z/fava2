use bech32::Bech32m;

use super::*;

const NPUB: &str = "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg";
const NSEC: &str = "nsec1vl029mgpspedva04g90vltkh6fvh240zqtv9k0t9af8935ke9laqsnlfe5";
const NPROFILE: &str = "nprofile1qqsrhuxx8l9ex335q7he0f09aej04zpazpl0ne2cgukyawd24mayt8gpp4mhxue69uhhytnc9e3k7mgpz4mhxue69uhkg6nzv9ejuumpv34kytnrdaksjlyr9p";

fn public_key() -> PublicKey {
    PublicKey::from_hex("7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e").unwrap()
}

fn id() -> EventId {
    EventId::from_byte_array([42; 32])
}

fn wire(prefix: &str, payload: &[u8]) -> String {
    bech32::encode::<Nip19Checksum>(Hrp::parse(prefix).unwrap(), payload).unwrap()
}

fn tlv(fields: &[(u8, &[u8])]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (kind, value) in fields {
        bytes.extend_from_slice(&[*kind, value.len().try_into().unwrap()]);
        bytes.extend_from_slice(value);
    }
    bytes
}

#[test]
fn nip19_published_vectors_encode_and_decode() {
    // https://github.com/nostr-protocol/nips/blob/master/19.md
    let private_key = [
        0x67, 0xde, 0xa2, 0xed, 0x01, 0x80, 0x72, 0xd6, 0x75, 0xf5, 0x41, 0x5e, 0xcf, 0xae, 0xd7,
        0xd2, 0x59, 0x75, 0x55, 0xe2, 0x02, 0xd8, 0x5b, 0x3d, 0x65, 0xea, 0x4e, 0x58, 0xd2, 0xd9,
        0x2f, 0xfa,
    ];
    let profile = Nip19::Nprofile {
        public_key: PublicKey::from_hex(
            "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d",
        )
        .unwrap(),
        relays: vec!["wss://r.x.com".into(), "wss://djbas.sadkb.com".into()],
    };
    for (encoded, expected) in [
        (NPUB, Nip19::Npub(public_key())),
        (NSEC, Nip19::Nsec(private_key)),
        (NPROFILE, profile),
    ] {
        assert_eq!(decode(encoded).unwrap(), expected);
        assert_eq!(encode(&expected).unwrap(), encoded);
        assert_eq!(decode(&encoded.to_uppercase()).unwrap(), expected);
    }
}

#[test]
fn all_seven_formats_encode_their_protocol_payload_and_decode_it() {
    let key = public_key();
    let id = id();
    let relay = "wss://relay.example";
    let kind = 70_000u32.to_be_bytes();
    let cases = [
        ("npub", Nip19::Npub(key), key.as_bytes().to_vec()),
        ("nsec", Nip19::Nsec([5; 32]), vec![5; 32]),
        ("note", Nip19::Note(id), id.as_bytes().to_vec()),
        (
            "nprofile",
            Nip19::Nprofile {
                public_key: key,
                relays: vec![relay.into()],
            },
            tlv(&[(0, key.as_bytes()), (1, relay.as_bytes())]),
        ),
        (
            "nevent",
            Nip19::Nevent {
                id,
                relays: vec![relay.into()],
                author: Some(key),
                kind: Some(70_000),
            },
            tlv(&[
                (0, id.as_bytes()),
                (1, relay.as_bytes()),
                (2, key.as_bytes()),
                (3, &kind),
            ]),
        ),
        (
            "naddr",
            Nip19::Naddr {
                identifier: "article:é😀".into(),
                public_key: key,
                kind: 70_000,
                relays: vec![relay.into()],
            },
            tlv(&[
                (0, "article:é😀".as_bytes()),
                (1, relay.as_bytes()),
                (2, key.as_bytes()),
                (3, &kind),
            ]),
        ),
        (
            "nrelay",
            Nip19::Nrelay(relay.into()),
            tlv(&[(0, relay.as_bytes())]),
        ),
    ];
    for (prefix, value, payload) in cases {
        let encoded = wire(prefix, &payload);
        assert_eq!(encode(&value).unwrap(), encoded, "{prefix}");
        assert_eq!(decode(&encoded).unwrap(), value, "{prefix}");
    }
}

#[test]
fn references_keep_empty_identifiers_optional_fields_and_full_width_kinds() {
    for value in [
        Nip19::Nprofile {
            public_key: public_key(),
            relays: vec![],
        },
        Nip19::Nevent {
            id: id(),
            relays: vec![],
            author: None,
            kind: None,
        },
        Nip19::Nevent {
            id: id(),
            relays: vec![],
            author: None,
            kind: Some(u32::MAX),
        },
        Nip19::Naddr {
            identifier: String::new(),
            public_key: public_key(),
            kind: 0,
            relays: vec![],
        },
        Nip19::Naddr {
            identifier: "id".into(),
            public_key: public_key(),
            kind: u32::MAX,
            relays: vec![],
        },
    ] {
        assert_eq!(decode(&encode(&value).unwrap()).unwrap(), value);
    }
}

#[test]
fn long_references_preserve_relay_spelling_order_and_duplicates() {
    let mut relays = vec!["WSS://Relay.Example:443/".into(), "wss://é.example".into()];
    relays.extend(std::iter::repeat_n("wss://relay.example/a".repeat(10), 8));
    let value = Nip19::Nprofile {
        public_key: public_key(),
        relays,
    };
    let encoded = encode(&value).unwrap();
    assert!(encoded.len() > 1023);
    assert!(encoded.len() < 5000);
    assert_eq!(decode(&encoded).unwrap(), value);
}

#[test]
fn unknown_or_inapplicable_tlvs_are_ignored_and_repeated_relays_are_kept() {
    let key = public_key();
    let bytes = tlv(&[
        (99, &[255, 0]),
        (3, &[255]), // The kind field does not apply to profiles.
        (1, b"wss://one.example"),
        (0, key.as_bytes()),
        (2, &[0]), // The author field does not apply to profiles.
        (1, b"wss://one.example"),
    ]);
    assert_eq!(
        decode(&wire("nprofile", &bytes)).unwrap(),
        Nip19::Nprofile {
            public_key: key,
            relays: vec!["wss://one.example".into(), "wss://one.example".into()],
        }
    );
}

#[test]
fn the_first_singular_field_wins() {
    let key = public_key();
    let bytes = tlv(&[
        (0, id().as_bytes()),
        (0, &[0]),
        (2, key.as_bytes()),
        (2, &[0]),
        (3, &u32::MAX.to_be_bytes()),
        (3, &[0]),
    ]);
    assert_eq!(
        decode(&wire("nevent", &bytes)).unwrap(),
        Nip19::Nevent {
            id: id(),
            relays: vec![],
            author: Some(key),
            kind: Some(u32::MAX),
        }
    );
}

#[test]
fn malformed_bech32_wrong_checksum_unknown_prefix_and_wrong_sizes_fail() {
    for encoded in [
        String::new(),
        NPUB[..NPUB.len() - 1].to_owned(),
        format!("N{}", &NPUB[1..]),
        bech32::encode::<Bech32m>(Hrp::parse("npub").unwrap(), &[0; 32]).unwrap(),
        wire("unknown", &[0; 32]),
        wire("npub", &[0; 31]),
        wire("nsec", &[0; 33]),
        wire("note", &[]),
    ] {
        assert!(decode(&encoded).is_err(), "{encoded}");
    }
}

#[test]
fn nonzero_or_excessive_bech32_padding_is_rejected() {
    use bech32::{ByteIterExt, Fe32, Fe32IterExt};

    let prefix = Hrp::parse("npub").unwrap();
    let mut data: Vec<_> = [0u8; 32].into_iter().bytes_to_fes().collect();
    *data.last_mut().unwrap() = Fe32::P;
    let nonzero: String = data
        .into_iter()
        .with_checksum::<Nip19Checksum>(&prefix)
        .chars()
        .collect();
    assert!(decode(&nonzero).is_err());

    let excessive: String = [Fe32::Q]
        .into_iter()
        .with_checksum::<Nip19Checksum>(&prefix)
        .chars()
        .collect();
    assert!(decode(&excessive).is_err());
}

#[test]
fn tlv_decoding_requires_complete_headers_values_and_required_fields() {
    let key = public_key();
    for prefix in ["nprofile", "nevent", "naddr", "nrelay"] {
        for payload in [vec![], vec![0], vec![0, 32, 1], tlv(&[(99, b"x")])] {
            assert!(decode(&wire(prefix, &payload)).is_err(), "{prefix}");
        }
    }
    for payload in [
        tlv(&[(0, b"id"), (2, key.as_bytes())]),
        tlv(&[(0, b"id"), (3, &1u32.to_be_bytes())]),
        tlv(&[(0, b"id"), (2, &[0; 31]), (3, &1u32.to_be_bytes())]),
        tlv(&[(0, b"id"), (2, key.as_bytes()), (3, &[0; 3])]),
        tlv(&[(0, &[255]), (2, key.as_bytes()), (3, &[0; 4])]),
    ] {
        assert!(decode(&wire("naddr", &payload)).is_err());
    }
    assert!(decode(&wire("nprofile", &tlv(&[(0, &[0; 31])]))).is_err());
    assert!(decode(&wire("nevent", &tlv(&[(0, &[0; 33])]))).is_err());
    assert!(decode(&wire("nrelay", &tlv(&[(0, &[255])]))).is_err());
    assert!(decode(&wire("nprofile", &tlv(&[(0, key.as_bytes()), (1, &[255])]))).is_err());
}

#[test]
fn tlv_fields_allow_255_bytes_and_reject_256_bytes_without_truncation() {
    for length in [255, 256] {
        for value in [
            Nip19::Nrelay("a".repeat(length)),
            Nip19::Nprofile {
                public_key: public_key(),
                relays: vec!["a".repeat(length)],
            },
            Nip19::Naddr {
                identifier: "a".repeat(length),
                public_key: public_key(),
                kind: 30_023,
                relays: vec![],
            },
        ] {
            if length == 255 {
                assert_eq!(decode(&encode(&value).unwrap()).unwrap(), value);
            } else {
                assert!(encode(&value).is_err());
            }
        }
    }
}

fn event_of(kind: u16, tags: &[&[&str]]) -> Event {
    Event {
        id: id(),
        pubkey: public_key(),
        created_at: fava_primitives::Timestamp::from_secs(1),
        kind,
        tags: tags
            .iter()
            .map(|row| fava_primitives::Tag::parse(row.iter().copied()).unwrap())
            .collect(),
        content: String::new(),
        sig: None,
    }
}

#[test]
fn an_addressable_event_encodes_as_naddr_from_its_coordinate() {
    let event = event_of(30_023, &[&["t", "x"], &["d", "intro"], &["d", "later"]]);
    let text = Nip19::encode_event(&event, ["wss://a.example", "wss://b.example"]).unwrap();
    assert_eq!(
        decode(&text).unwrap(),
        Nip19::Naddr {
            identifier: "intro".into(),
            public_key: public_key(),
            kind: 30_023,
            relays: vec!["wss://a.example".into(), "wss://b.example".into()],
        }
    );
}

#[test]
fn an_addressable_event_without_a_d_tag_has_the_empty_identifier() {
    let text = Nip19::encode_event(&event_of(30_000, &[]), Vec::<String>::new()).unwrap();
    assert_eq!(
        decode(&text).unwrap(),
        Nip19::Naddr {
            identifier: String::new(),
            public_key: public_key(),
            kind: 30_000,
            relays: vec![],
        }
    );
}

#[test]
fn every_other_kind_encodes_as_nevent_with_author_and_kind() {
    for kind in [0, 1, 3, 10_002, 20_001, 29_999, 40_000, 65_535] {
        let event = event_of(kind, &[&["d", "ignored"]]);
        let text = Nip19::encode_event(&event, ["wss://a.example"]).unwrap();
        assert_eq!(
            decode(&text).unwrap(),
            Nip19::Nevent {
                id: id(),
                relays: vec!["wss://a.example".into()],
                author: Some(public_key()),
                kind: Some(u32::from(kind)),
            },
            "kind {kind}"
        );
    }
}

#[test]
fn encode_event_fails_on_a_relay_hint_over_255_bytes() {
    assert!(Nip19::encode_event(&event_of(1, &[]), ["a".repeat(256)]).is_err());
}

#[test]
fn a_public_key_without_hints_encodes_as_npub() {
    let text = Nip19::encode_pubkey(&public_key(), Vec::<String>::new()).unwrap();
    assert_eq!(decode(&text).unwrap(), Nip19::Npub(public_key()));
    assert!(text.starts_with("npub1"));
}

#[test]
fn a_public_key_with_hints_encodes_as_nprofile_in_order() {
    let text = Nip19::encode_pubkey(&public_key(), ["wss://b.example", "wss://a.example"]).unwrap();
    assert_eq!(
        decode(&text).unwrap(),
        Nip19::Nprofile {
            public_key: public_key(),
            relays: vec!["wss://b.example".into(), "wss://a.example".into()],
        }
    );
}

#[test]
fn encode_pubkey_fails_on_a_relay_hint_over_255_bytes() {
    assert!(Nip19::encode_pubkey(&public_key(), ["a".repeat(256)]).is_err());
}

#[test]
fn text_references_keep_utf8_ranges_hints_and_duplicates() {
    use super::{Nip27Target, nip27_references};

    let key = PublicKey::from_byte_array([3; 32]);
    let token = encode(&Nip19::Nprofile {
        public_key: key,
        relays: vec!["wss://relay.example/path".into()],
    })
    .unwrap();
    let content = format!("🧑🏽‍💻 é [NOSTR:{token}]: {token}.");
    let references = nip27_references(&content);
    assert_eq!(references.len(), 2);
    for reference in &references {
        assert_eq!(
            &content[reference.start as usize..reference.end as usize],
            reference.original,
        );
        assert_eq!(
            reference.target,
            Nip27Target::Profile {
                public_key: key,
                relays: vec!["wss://relay.example/path".into()],
            },
        );
    }
    assert_eq!(references[0].original, format!("NOSTR:{token}"));
    assert_eq!(references[1].original, token);
}

#[test]
fn text_references_ignore_secrets_and_malformed_words() {
    use super::nip27_references;

    let secret = encode(&Nip19::Nsec([0; 32])).unwrap();
    let relay = encode(&Nip19::Nrelay("wss://relay.example".into())).unwrap();
    let token = encode(&Nip19::Npub(PublicKey::from_byte_array([3; 32]))).unwrap();
    let content = format!(
        "nostr:{secret} nostr:{relay} nostr:npub1garbage nostr:{token}_suffix prefix{token}"
    );
    assert!(nip27_references(&content).is_empty());
}

#[test]
fn a_reference_survives_adjacent_non_ascii_text_without_spaces() {
    use super::{Nip27Target, nip27_references};

    let key = PublicKey::from_byte_array([3; 32]);
    let token = format!("nostr:{}", encode(&Nip19::Npub(key)).unwrap());
    let source = format!("你好{token}καλημέρα");
    let references = nip27_references(&source);
    assert_eq!(references.len(), 1);
    let reference = &references[0];
    assert_eq!(reference.original, token);
    assert_eq!(reference.target, Nip27Target::Pubkey(key));
    assert_eq!(
        &source[reference.start as usize..reference.end as usize],
        token
    );
}
