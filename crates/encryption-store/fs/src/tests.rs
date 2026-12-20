use super::*;

fn key(byte: u8) -> PublicKey {
    PublicKey::from_byte_array([byte; 32])
}

fn store(name: &str) -> FsEncryptionStore {
    let directory = std::env::temp_dir().join(format!(
        "fava-encryption-store-fs-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&directory);
    FsEncryptionStore::new(directory)
}

#[test]
fn a_recorded_payload_is_read_back_under_the_same_reader_peer_and_ciphertext() {
    let store = store("round-trip");
    assert_eq!(store.plaintext(key(1), key(2), "cipher"), None);

    store.record(key(1), key(2), "cipher", "plain");

    assert_eq!(
        store.plaintext(key(1), key(2), "cipher").as_deref(),
        Some("plain")
    );
    assert_eq!(store.plaintext(key(3), key(2), "cipher"), None);
    assert_eq!(store.plaintext(key(1), key(3), "cipher"), None);
    assert_eq!(store.plaintext(key(1), key(2), "other"), None);
}

#[test]
fn the_file_is_the_hash_with_the_raw_extension_and_holds_the_plaintext() {
    let store = store("layout");
    store.record(key(1), key(2), "cipher", "plain");

    let mut hash = Sha256::new();
    hash.update([1; 32]);
    hash.update([2; 32]);
    hash.update(b"cipher");
    let name: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let files: Vec<_> = std::fs::read_dir(&store.directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();

    assert_eq!(files, [format!("{name}.raw")]);
    assert_eq!(
        std::fs::read_to_string(store.directory.join(format!("{name}.raw"))).unwrap(),
        "plain"
    );
}

#[test]
fn readers_see_a_complete_payload_during_concurrent_records() {
    let store = store("concurrent-records");
    let reader = key(1);
    let peer = key(2);
    let plaintext = "plain".repeat(16_384);
    store.record(reader, peer, "cipher", &plaintext);

    let ready = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                ready.wait();
                for _ in 0..64 {
                    store.record(reader, peer, "cipher", &plaintext);
                }
            });
        }
        ready.wait();
        for _ in 0..512 {
            let actual = store.plaintext(reader, peer, "cipher");
            assert!(
                actual.as_deref() == Some(plaintext.as_str()),
                "read {:?} bytes instead of the full {} bytes",
                actual.as_ref().map(String::len),
                plaintext.len()
            );
        }
    });

    std::fs::remove_dir_all(&store.directory).unwrap();
}
