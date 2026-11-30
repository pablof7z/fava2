use std::collections::HashSet;

use fava_primitives::Timestamp;

use crate::{BlobDescriptor, BlobHash, BlossomUrl, ServerUrl};

#[test]
fn server_url_parses_normalizes_and_preserves_trailing_slash_spelling() {
    let bare = ServerUrl::parse("https://blossom.example.com").unwrap();
    let slashed = ServerUrl::parse("https://blossom.example.com/").unwrap();
    let upper = ServerUrl::parse("HTTPS://BLOSSOM.EXAMPLE.COM:443").unwrap();

    assert_eq!(bare.as_str(), "https://blossom.example.com");
    assert_eq!(slashed.as_str(), "https://blossom.example.com/");
    assert_eq!(upper.as_str(), "https://blossom.example.com");

    assert_eq!(bare, slashed);
    assert_eq!(bare, upper);
    let mut set = HashSet::new();
    set.insert(bare.clone());
    assert!(set.contains(&slashed));
    assert!(set.contains(&upper));

    let prefix_bare = ServerUrl::parse("http://localhost:8080/media/v1").unwrap();
    let prefix_slashed = ServerUrl::parse("http://localhost:8080/media/v1/").unwrap();
    assert_eq!(prefix_bare.as_str(), "http://localhost:8080/media/v1");
    assert_eq!(prefix_slashed.as_str(), "http://localhost:8080/media/v1/");
    assert_eq!(prefix_bare, prefix_slashed);
    assert_eq!(
        prefix_slashed.upload_url(),
        "http://localhost:8080/media/v1/upload"
    );
}

#[test]
fn server_url_rejects_invalid_inputs() {
    for bad in [
        "",
        "not-a-url",
        "wss://relay.example.com",
        "ws://relay.example.com",
        "ftp://files.example.com",
        "file:///etc/passwd",
        "https://",
        "https:///no-host",
        "https://a.example?query=1",
        "https://a.example#frag",
        "https://a.example://b.example",
    ] {
        assert!(ServerUrl::parse(bad).is_err(), "expected error for {bad:?}");
    }
}

#[test]
fn blob_hash_known_vectors_hex_and_serde() {
    let empty = BlobHash::sha256(b"");
    assert_eq!(
        empty.to_hex(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );

    let hello = BlobHash::sha256(b"hello");
    let expected = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    assert_eq!(hello.to_hex(), expected);
    assert_eq!(BlobHash::from_hex(&expected.to_uppercase()).unwrap(), hello);
    assert_eq!(BlobHash::from_byte_array(hello.to_bytes()), hello);
    assert_eq!(hello.as_bytes(), &hello.to_bytes());

    let json = serde_json::to_string(&hello).unwrap();
    assert_eq!(json, format!("\"{expected}\""));
    let decoded: BlobHash = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, hello);

    for bad in [
        "",
        "2cf24d",
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b982400",
    ] {
        assert!(
            BlobHash::from_hex(bad).is_err(),
            "expected error for {bad:?}"
        );
    }
}

#[test]
fn blossom_url_parses_extensions_prefixes_and_uppercase_hex() {
    let hash = BlobHash::sha256(b"image bytes");
    let hex_upper = hash.to_hex().to_uppercase();

    let plain = BlossomUrl::parse(&format!("https://cdn.example.com/{}", hash.to_hex())).unwrap();
    assert_eq!(
        plain.server(),
        &ServerUrl::parse("https://cdn.example.com").unwrap()
    );
    assert_eq!(plain.sha256(), hash);
    assert_eq!(plain.extension(), None);
    assert_eq!(
        plain.as_str(),
        format!("https://cdn.example.com/{}", hash.to_hex())
    );

    let with_prefix_and_ext = BlossomUrl::parse(&format!(
        "https://files.example.com/blossom/v1/{hex_upper}.tar.gz"
    ))
    .unwrap();
    assert_eq!(
        with_prefix_and_ext.server(),
        &ServerUrl::parse("https://files.example.com/blossom/v1").unwrap()
    );
    assert_eq!(with_prefix_and_ext.sha256(), hash);
    assert_eq!(with_prefix_and_ext.extension(), Some("tar.gz"));
    assert_eq!(
        with_prefix_and_ext.to_string(),
        format!(
            "https://files.example.com/blossom/v1/{}.tar.gz",
            hash.to_hex()
        )
    );

    let built = BlossomUrl::new(
        ServerUrl::parse("https://cdn.example.com/").unwrap(),
        hash,
        Some(".png".to_owned()),
    );
    assert_eq!(built.extension(), Some("png"));
    assert_eq!(
        built.as_str(),
        format!("https://cdn.example.com/{}.png", hash.to_hex())
    );
}

#[test]
fn blossom_url_rejects_invalid_urls() {
    let hash = BlobHash::sha256(b"x").to_hex();
    for bad in [
        "https://cdn.example.com/",
        "https://cdn.example.com/not-a-hash.png",
        &format!("wss://cdn.example.com/{hash}"),
        &format!("https://cdn.example.com/{hash}/"),
        &format!("https://cdn.example.com/{hash}."),
        &format!("https://cdn.example.com/{hash}.p ng"),
    ] {
        assert!(
            BlossomUrl::parse(bad).is_err(),
            "expected error for {bad:?}"
        );
    }
}

#[test]
fn blob_descriptor_under_validates_optional_and_extra_fields() {
    let hash = BlobHash::sha256(b"payload");
    let minimal = format!(
        r#"{{"url":"https://cdn.example.com/{h}.bin","sha256":"{h}","size":7,"nip94":[["m","application/octet-stream"]]}}"#,
        h = hash.to_hex()
    );
    let parsed: BlobDescriptor = serde_json::from_str(&minimal).unwrap();
    assert_eq!(parsed.sha256, hash);
    assert_eq!(parsed.size, 7);
    assert_eq!(parsed.mime_type, None);
    assert_eq!(parsed.uploaded, Timestamp::zero());

    let full = format!(
        r#"{{"url":"https://cdn.example.com/{h}.png","sha256":"{h}","size":42,"type":"image/png","uploaded":1708771927}}"#,
        h = hash.to_hex()
    );
    let parsed_full: BlobDescriptor = serde_json::from_str(&full).unwrap();
    assert_eq!(parsed_full.mime_type.as_deref(), Some("image/png"));
    assert_eq!(parsed_full.uploaded, Timestamp::from_secs(1_708_771_927));
}
