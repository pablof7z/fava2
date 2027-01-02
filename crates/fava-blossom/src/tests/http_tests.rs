use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use fava::Signer;
use fava_event_builder::EventBuilderExt;
use fava_primitives::{RelayUrl, Timestamp};
use fava_signer::SignError;
use fava_signer_local::LocalSigner;
use fava_test_support::TestAccount;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Notify;

use super::{
    HttpResponse, closed_server_url, read_http_head, spawn_http_server, spawn_raw_server,
    test_fava, test_fava_with_relay,
};
use crate::{
    BlobDescriptor, BlobHash, BlossomError, BlossomUrl, CancellationToken, DownloadChunk,
    FavaBlossom, KIND_AUTH, ServerFailureKind, ServerList, ServerUrl, TransferProgress,
    UploadSource,
};

fn descriptor_json(server: &ServerUrl, hash: BlobHash, size: usize, mime: Option<&str>) -> String {
    let url = format!(
        "{}/{}.bin",
        server.as_str().trim_end_matches('/'),
        hash.to_hex()
    );
    let mime_field = match mime {
        Some(m) => format!(r#","type":"{m}""#),
        None => String::new(),
    };
    format!(
        r#"{{"url":"{url}","sha256":"{}","size":{size}{mime_field},"uploaded":1708771927}}"#,
        hash.to_hex()
    )
}

#[tokio::test]
async fn upload_bytes_verifies_headers_auth_and_accepts_200_and_201() {
    let fava = test_fava();
    let signer: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    let pubkey = signer.public_key();
    fava.log_in(Arc::clone(&signer));

    let payload = Bytes::from_static(b"hello blossom upload");
    let expected_hash = BlobHash::sha256(&payload);

    for status in [200u16, 201u16] {
        let captured = Arc::new(Mutex::new(None));
        let captured_clone = Arc::clone(&captured);
        let server = spawn_http_server(move |req| {
            let captured_clone = Arc::clone(&captured_clone);
            async move {
                let auth = req.decode_nostr_auth().expect("valid Nostr auth header");
                auth.verify().expect("valid auth signature");
                let hash = BlobHash::sha256(&req.body);
                let host = req.header("host").unwrap_or("127.0.0.1").to_owned();
                let server_url = ServerUrl::parse(&format!("http://{host}")).unwrap();
                let body = descriptor_json(
                    &server_url,
                    hash,
                    req.body.len(),
                    req.header("content-type"),
                );
                *captured_clone.lock().unwrap() = Some((req, auth));
                HttpResponse::new(status, "OK", body).header("Content-Type", "application/json")
            }
        })
        .await;

        let descriptor = fava
            .blossom_upload(server.url.clone(), UploadSource::bytes(payload.clone()))
            .content_type("text/plain")
            .send()
            .await
            .unwrap();

        assert_eq!(descriptor.sha256, expected_hash);
        assert_eq!(descriptor.size, payload.len() as u64);
        assert_eq!(descriptor.mime_type.as_deref(), Some("text/plain"));

        let (req, auth) = captured.lock().unwrap().take().unwrap();
        assert_eq!(req.method, "PUT");
        assert_eq!(req.target, "/upload");
        assert_eq!(req.header("content-type"), Some("text/plain"));
        assert_eq!(
            req.header("x-sha-256"),
            Some(expected_hash.to_hex().as_str())
        );
        assert_eq!(
            req.header("content-length"),
            Some(payload.len().to_string().as_str())
        );
        assert_eq!(req.body, payload.as_ref());
        assert_eq!(auth.kind, KIND_AUTH);
        assert_eq!(auth.pubkey, pubkey);
        assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "upload"]));
        assert!(
            auth.tags
                .iter()
                .any(|t| t.as_slice() == ["x", &expected_hash.to_hex()])
        );
    }
}

#[tokio::test]
async fn upload_rejects_descriptor_for_different_blob() {
    let fava = test_fava();
    fava.log_in(Arc::new(LocalSigner::generate()));
    let payload = Bytes::from_static(b"attachment from the composer");
    let server = spawn_http_server(|req| async move {
        let wrong_hash = BlobHash::sha256(b"a different blob");
        let host = req.header("host").unwrap();
        let origin = ServerUrl::parse(&format!("http://{host}")).unwrap();
        let descriptor = descriptor_json(&origin, wrong_hash, req.body.len(), None);
        HttpResponse::new(200, "OK", descriptor).header("Content-Type", "application/json")
    })
    .await;

    let result = fava
        .blossom_upload(server.url.clone(), UploadSource::bytes(payload))
        .send()
        .await;
    assert!(
        matches!(&result, Err(BlossomError::InvalidResponse { server: rejected, .. }) if rejected == &server.url),
        "expected rejection of a mismatched descriptor, got {result:?}"
    );
}

#[tokio::test]
async fn upload_large_file_streams_in_chunks_with_progress_and_integrity() {
    let fava = test_fava();
    let signer: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    fava.log_in(signer);

    // 300 KiB file -> 5 chunks at 64 KiB each.
    let size = 300 * 1024 + 137;
    let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    let expected_hash = BlobHash::sha256(&data);

    let temp_dir = tempfile::tempdir().unwrap();
    let file_path = temp_dir.path().join("large.bin");
    std::fs::write(&file_path, &data).unwrap();

    let received = Arc::new(Mutex::new(Vec::new()));
    let received_clone = Arc::clone(&received);
    let server = spawn_http_server(move |req| {
        let received_clone = Arc::clone(&received_clone);
        async move {
            let hash = BlobHash::sha256(&req.body);
            let len = req.body.len();
            *received_clone.lock().unwrap() = req.body;
            let body = format!(
                r#"{{"url":"http://example/blob","sha256":"{}","size":{len},"uploaded":1700000000}}"#,
                hash.to_hex()
            );
            HttpResponse::new(200, "OK", body)
        }
    })
    .await;

    let progress_events = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let progress_clone = Arc::clone(&progress_events);

    let descriptor = fava
        .blossom_upload(server.url.clone(), UploadSource::file(&file_path))
        .content_type("application/octet-stream")
        .on_progress(move |p| {
            progress_clone.lock().unwrap().push(p);
        })
        .send()
        .await
        .unwrap();

    assert_eq!(descriptor.sha256, expected_hash);
    assert_eq!(descriptor.size, size as u64);
    assert_eq!(*received.lock().unwrap(), data);

    let events = progress_events.lock().unwrap();
    assert!(
        events.len() >= 5,
        "expected >= 5 chunks for 300 KiB file, got {}",
        events.len()
    );
    let mut prev = 0;
    for p in events.iter() {
        assert!(p.transferred > prev);
        assert_eq!(p.total, Some(size as u64));
        prev = p.transferred;
    }
    assert_eq!(prev, size as u64);
}

#[tokio::test]
async fn upload_reader_streams_prehashed_async_read() {
    let fava = test_fava();
    let other_signer: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    let expected_pubkey = other_signer.public_key();

    let data: Vec<u8> = (0..(150 * 1024)).map(|i| ((i * 7) % 256) as u8).collect();
    let expected_hash = BlobHash::sha256(&data);
    let total_size = data.len() as u64;

    let (mut writer, reader) = tokio::io::duplex(16 * 1024);
    let data_for_writer = data.clone();
    tokio::spawn(async move {
        for chunk in data_for_writer.chunks(16 * 1024) {
            writer.write_all(chunk).await.unwrap();
        }
        writer.shutdown().await.unwrap();
    });

    let seen_pubkey = Arc::new(Mutex::new(None));
    let seen_pubkey_clone = Arc::clone(&seen_pubkey);
    let server = spawn_http_server(move |req| {
        let seen_pubkey_clone = Arc::clone(&seen_pubkey_clone);
        async move {
            let auth = req.decode_nostr_auth().unwrap();
            auth.verify().unwrap();
            *seen_pubkey_clone.lock().unwrap() = Some(auth.pubkey);
            let hash = BlobHash::sha256(&req.body);
            let body = format!(
                r#"{{"url":"http://example/blob","sha256":"{}","size":{},"uploaded":1700000000}}"#,
                hash.to_hex(),
                req.body.len()
            );
            HttpResponse::new(200, "OK", body)
        }
    })
    .await;

    let progress_count = Arc::new(AtomicUsize::new(0));
    let progress_count_clone = Arc::clone(&progress_count);
    let descriptor = fava
        .blossom_upload(
            server.url.clone(),
            UploadSource::reader(reader, expected_hash, total_size),
        )
        .with_session(other_signer)
        .on_progress(move |_| {
            progress_count_clone.fetch_add(1, Ordering::SeqCst);
        })
        .send()
        .await
        .unwrap();

    assert_eq!(descriptor.sha256, expected_hash);
    assert_eq!(descriptor.size, total_size);
    assert_eq!(*seen_pubkey.lock().unwrap(), Some(expected_pubkey));
    assert!(progress_count.load(Ordering::SeqCst) >= 2);
}

#[tokio::test]
async fn upload_error_handling_x_reason_no_signer_io_and_mid_upload_cancel() {
    let fava = test_fava();
    let server = spawn_http_server(|_req| async {
        HttpResponse::new(413, "Payload Too Large", "")
            .header("X-Reason", "Blob exceeds 10 MiB limit")
    })
    .await;

    // Logged out -> SignError::NoSigner
    let err = fava
        .blossom_upload(
            server.url.clone(),
            UploadSource::bytes(Bytes::from_static(b"x")),
        )
        .send()
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Sign(SignError::NoSigner));

    // Logged in -> server 413 with X-Reason
    let logged_in = Arc::new(LocalSigner::generate()) as Arc<dyn Signer>;
    let read_only = fava::Session::ReadOnly(logged_in.public_key());
    fava.log_in(logged_in);

    // Explicit read-only session overrides logged-in signer and fails with NoSigner when signing is needed.
    let err = fava
        .blossom_upload(
            server.url.clone(),
            UploadSource::bytes(Bytes::from_static(b"x")),
        )
        .with_session(read_only.clone())
        .send()
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Sign(SignError::NoSigner));

    let err = fava
        .blossom_delete(server.url.clone(), BlobHash::sha256(b"x"))
        .with_session(read_only)
        .send()
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Sign(SignError::NoSigner));

    let err = fava
        .blossom_upload(
            server.url.clone(),
            UploadSource::bytes(Bytes::from_static(b"x")),
        )
        .send()
        .await
        .unwrap_err();
    assert_eq!(
        err,
        BlossomError::Server {
            server: server.url.clone(),
            status: 413,
            reason: Some("Blob exceeds 10 MiB limit".to_owned()),
        }
    );

    // Nonexistent file -> Io error
    let err = fava
        .blossom_upload(
            server.url.clone(),
            UploadSource::file("/nonexistent/fava-blossom-missing-file.bin"),
        )
        .send()
        .await
        .unwrap_err();
    assert!(matches!(err, BlossomError::Io(_)));

    // Mid-upload cancellation using a slow AsyncRead + server reading slowly
    let (mut writer, reader) = tokio::io::duplex(4096);
    let chunk_sent = Arc::new(Notify::new());
    let chunk_sent_clone = Arc::clone(&chunk_sent);
    let total = 256 * 1024u64;
    let fake_hash = BlobHash::sha256(b"partial");

    let slow_server = spawn_raw_server(move |mut stream| {
        let chunk_sent_clone = Arc::clone(&chunk_sent_clone);
        async move {
            let mut buf_reader = BufReader::new(&mut stream);
            let _ = read_http_head(&mut buf_reader).await;
            let mut first = [0u8; 1024];
            let _ = buf_reader.read(&mut first).await;
            chunk_sent_clone.notify_one();
            // Keep connection open until client cancels.
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    })
    .await;

    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    tokio::spawn(async move {
        writer.write_all(&vec![0xAB; 2048]).await.unwrap();
        chunk_sent.notified().await;
        cancel_trigger.cancel();
        // Keep writer alive briefly so reader doesn't EOF before cancel takes effect.
        tokio::time::sleep(Duration::from_secs(5)).await;
        drop(writer);
    });

    let err = tokio::time::timeout(
        Duration::from_secs(3),
        fava.blossom_upload(
            slow_server.url.clone(),
            UploadSource::reader(reader, fake_hash, total),
        )
        .cancel_token(cancel)
        .send(),
    )
    .await
    .expect("cancelled upload finishes promptly")
    .unwrap_err();
    assert_eq!(err, BlossomError::Cancelled);
}

#[tokio::test]
async fn download_streams_chunks_incrementally_before_server_finishes() {
    let fava = test_fava();
    let part1 = b"first streamed chunk - ".to_vec();
    let part2 = b"second streamed chunk after barrier!".to_vec();
    let mut full = part1.clone();
    full.extend_from_slice(&part2);
    let expected_hash = BlobHash::sha256(&full);

    let gate = Arc::new(Notify::new());
    let gate_server = Arc::clone(&gate);
    let part1_server = part1.clone();
    let part2_server = part2.clone();
    let total_len = full.len();

    let server = spawn_raw_server(move |mut stream| {
        let gate_server = Arc::clone(&gate_server);
        let part1_server = part1_server.clone();
        let part2_server = part2_server.clone();
        async move {
            let mut reader = BufReader::new(&mut stream);
            let (method, target, _) = read_http_head(&mut reader).await.unwrap();
            assert_eq!(method, "GET");
            assert!(target.ends_with(".bin"));

            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {total_len}\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(head.as_bytes()).await.unwrap();
            stream.write_all(&part1_server).await.unwrap();
            stream.flush().await.unwrap();

            // Block until the client proves it already received part1!
            gate_server.notified().await;

            stream.write_all(&part2_server).await.unwrap();
            stream.flush().await.unwrap();
        }
    })
    .await;

    let url = BlossomUrl::new(server.url.clone(), expected_hash, Some("bin".to_owned()));
    let progress = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let progress_clone = Arc::clone(&progress);

    let mut stream = fava
        .blossom_download(url)
        .on_progress(move |p| progress_clone.lock().unwrap().push(p))
        .stream()
        .await
        .unwrap();

    assert_eq!(stream.sha256(), expected_hash);
    assert_eq!(stream.server(), &server.url);
    assert_eq!(stream.content_type(), Some("application/octet-stream"));
    assert_eq!(stream.content_length(), Some(total_len as u64));

    // Read until we have all of part1 BEFORE releasing the server barrier!
    let mut collected = Vec::new();
    while collected.len() < part1.len() {
        let chunk = tokio::time::timeout(Duration::from_secs(3), stream.next())
            .await
            .expect("chunk 1 must arrive before server sends chunk 2")
            .unwrap()
            .unwrap();
        match chunk {
            DownloadChunk::Data(bytes) => collected.extend_from_slice(&bytes),
            DownloadChunk::Reset { .. } => panic!("unexpected reset"),
        }
    }
    assert_eq!(collected, part1);

    // Release the server so it sends part2.
    gate.notify_one();

    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .expect("chunk 2 arrives promptly")
    {
        match chunk.unwrap() {
            DownloadChunk::Data(bytes) => collected.extend_from_slice(&bytes),
            DownloadChunk::Reset { .. } => panic!("unexpected reset"),
        }
    }
    assert_eq!(collected, full);

    let reports = progress.lock().unwrap();
    assert!(reports.len() >= 2);
    assert_eq!(reports.last().unwrap().transferred, total_len as u64);
    assert_eq!(reports.last().unwrap().total, Some(total_len as u64));
}

#[tokio::test]
async fn download_retries_on_401_and_403_with_get_auth() {
    let payload = b"private blob behind auth".to_vec();
    let hash = BlobHash::sha256(&payload);

    for challenge_status in [401u16, 403u16] {
        let fava = test_fava();
        let signer: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
        let expected_pubkey = signer.public_key();
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_clone = Arc::clone(&attempts);
        let payload_clone = payload.clone();

        let server = spawn_http_server(move |req| {
            let attempts_clone = Arc::clone(&attempts_clone);
            let payload_clone = payload_clone.clone();
            async move {
                attempts_clone.fetch_add(1, Ordering::SeqCst);
                if let Some(auth) = req.decode_nostr_auth() {
                    auth.verify().unwrap();
                    assert_eq!(auth.pubkey, expected_pubkey);
                    assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "get"]));
                    assert!(
                        auth.tags
                            .iter()
                            .any(|t| t.as_slice() == ["x", &hash.to_hex()])
                    );
                    HttpResponse::new(200, "OK", payload_clone)
                } else {
                    HttpResponse::new(challenge_status, "Auth Required", "")
                        .header("X-Reason", "Login required")
                }
            }
        })
        .await;

        // Without signer, fails with Http 401/403 and no retry.
        let err = fava
            .blossom_download(hash)
            .servers([server.url.clone()])
            .bytes()
            .await
            .unwrap_err();
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        match err {
            BlossomError::AllServersFailed(failures) => {
                assert_eq!(failures.len(), 1);
                assert_eq!(
                    failures[0].kind,
                    ServerFailureKind::Http {
                        status: challenge_status,
                        reason: Some("Login required".to_owned()),
                    }
                );
            }
            other => panic!("unexpected error: {other:?}"),
        }

        // With logged-in signer, attempts unauthenticated first, then retries with t="get" auth.
        attempts.store(0, Ordering::SeqCst);
        fava.log_in(Arc::clone(&signer));
        let downloaded = fava
            .blossom_download(hash)
            .servers([server.url.clone()])
            .bytes()
            .await
            .unwrap();
        assert_eq!(downloaded.as_ref(), payload.as_slice());
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
    }
}

#[tokio::test]
async fn download_falls_back_on_http_errors_transport_midstream_drop_and_hash_mismatch() {
    let fava = test_fava();
    let good_bytes = b"authentic verified blob payload".to_vec();
    let expected_hash = BlobHash::sha256(&good_bytes);

    // 1. Dead port (transport error)
    let dead_url = closed_server_url().await;

    // 2. 404 Not Found with X-Reason
    let hits_404 = Arc::new(AtomicUsize::new(0));
    let hits_404_clone = Arc::clone(&hits_404);
    let server_404 = spawn_http_server(move |_req| {
        let hits_404_clone = Arc::clone(&hits_404_clone);
        async move {
            hits_404_clone.fetch_add(1, Ordering::SeqCst);
            HttpResponse::new(404, "Not Found", "").header("X-Reason", "Blob missing")
        }
    })
    .await;

    // 3. Mid-stream TCP drop after partial bytes
    let server_drop = spawn_raw_server(|mut stream| async move {
        let mut reader = BufReader::new(&mut stream);
        let _ = read_http_head(&mut reader).await;
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 10000\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(b"partial-truncated-bytes").await;
        let _ = stream.flush().await;
        // Drop TCP stream before sending remaining bytes!
    })
    .await;

    // 4. Corrupt server (200 OK full body, wrong SHA-256)
    let server_corrupt = spawn_http_server(|_req| async {
        HttpResponse::new(
            200,
            "OK",
            b"corrupted bytes that do not match hash".to_vec(),
        )
    })
    .await;

    // 5. Good server
    let good_bytes_clone = good_bytes.clone();
    let server_good = spawn_http_server(move |_req| {
        let good_bytes_clone = good_bytes_clone.clone();
        async move { HttpResponse::new(200, "OK", good_bytes_clone) }
    })
    .await;

    // Include duplicate server_404 with trailing slash to verify deduplication!
    let dup_404 = ServerUrl::parse(&format!("{}/", server_404.url.as_str())).unwrap();

    let progress_resets = Arc::new(AtomicUsize::new(0));
    let progress_resets_clone = Arc::clone(&progress_resets);
    let mut stream = fava
        .blossom_download(expected_hash)
        .servers([
            dead_url.clone(),
            server_404.url.clone(),
            dup_404,
            server_drop.url.clone(),
            server_corrupt.url.clone(),
            server_good.url.clone(),
        ])
        .on_progress(move |p| {
            if p.transferred == 0 {
                progress_resets_clone.fetch_add(1, Ordering::SeqCst);
            }
        })
        .stream()
        .await
        .unwrap();

    // Opening should have skipped dead + 404 (only hitting 404 once due to dedup) and landed on server_drop.
    assert_eq!(hits_404.load(Ordering::SeqCst), 1);
    assert_eq!(stream.server(), &server_drop.url);

    let mut resets = Vec::new();
    let mut buf = Vec::new();
    while let Some(item) = stream.next().await {
        match item.unwrap() {
            DownloadChunk::Data(chunk) => buf.extend_from_slice(&chunk),
            DownloadChunk::Reset { server } => {
                resets.push(server);
                buf.clear();
            }
        }
    }

    assert_eq!(buf, good_bytes);
    // Two resets: drop -> corrupt, then corrupt -> good!
    assert_eq!(
        resets,
        vec![server_corrupt.url.clone(), server_good.url.clone()]
    );
    assert_eq!(progress_resets.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn download_hash_mismatch_with_no_fallback_returns_all_servers_failed() {
    let fava = test_fava();
    let expected_hash = BlobHash::sha256(b"expected content");
    let bad_bytes = b"tampered content".to_vec();
    let bad_hash = BlobHash::sha256(&bad_bytes);

    let server = spawn_http_server(move |_req| {
        let bad_bytes = bad_bytes.clone();
        async move { HttpResponse::new(200, "OK", bad_bytes) }
    })
    .await;

    let err = fava
        .blossom_download(expected_hash)
        .servers([server.url.clone()])
        .bytes()
        .await
        .unwrap_err();

    match err {
        BlossomError::AllServersFailed(failures) => {
            assert_eq!(failures.len(), 1);
            assert_eq!(failures[0].server, server.url);
            assert_eq!(
                failures[0].kind,
                ServerFailureKind::HashMismatch {
                    expected: expected_hash,
                    actual: bad_hash,
                }
            );
        }
        other => panic!("expected AllServersFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn download_resolves_author_10063_lazily_only_when_needed() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = test_fava_with_relay(&relay);
    let author = TestAccount::new("author");

    let payload = b"author fallback blob".to_vec();
    let hash = BlobHash::sha256(&payload);

    let payload_primary = payload.clone();
    let primary = spawn_http_server(move |_req| {
        let payload_primary = payload_primary.clone();
        async move { HttpResponse::new(200, "OK", payload_primary) }
    })
    .await;

    // 1. Primary succeeds -> author's kind 10063 MUST NOT be queried over relays!
    let url = BlossomUrl::new(primary.url.clone(), hash, None);
    let got = fava
        .blossom_download(url)
        .author(author.public_key())
        .bytes()
        .await
        .unwrap();
    assert_eq!(got.as_ref(), payload.as_slice());
    assert!(
        transport.reqs().is_empty(),
        "lazy author discovery must not subscribe when primary succeeds"
    );

    // 2. Primary 404s -> lazily fetches author's kind 10063 from mock relay and downloads!
    let failing = spawn_http_server(|_req| async { HttpResponse::new(404, "Not Found", "") }).await;
    let payload_author = payload.clone();
    let author_server = spawn_http_server(move |_req| {
        let payload_author = payload_author.clone();
        async move { HttpResponse::new(200, "OK", payload_author) }
    })
    .await;

    let server_list_event = author
        .signer()
        .sign(
            ServerList::new()
                .add_server(&author_server.url)
                .created_at(Timestamp::from_secs(100)),
        )
        .await
        .unwrap();
    transport.relay(&relay).store([server_list_event]);

    let failing_url = BlossomUrl::new(failing.url.clone(), hash, None);
    let got = tokio::time::timeout(
        Duration::from_secs(3),
        fava.blossom_download(failing_url)
            .author(author.public_key())
            .bytes(),
    )
    .await
    .expect("author fallback download finishes")
    .unwrap();
    assert_eq!(got.as_ref(), payload.as_slice());
    assert!(!transport.reqs().is_empty());

    // 3. No servers at all -> NoServers
    let nobody = TestAccount::new("nobody").public_key();
    let err = fava.blossom_download(hash).bytes().await.unwrap_err();
    assert_eq!(err, BlossomError::NoServers);

    // Unknown author with empty relay backfill -> NoServers
    let err = tokio::time::timeout(
        Duration::from_secs(3),
        fava.blossom_download(hash).author(nobody).bytes(),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(err, BlossomError::NoServers);
}

#[tokio::test]
async fn download_midstream_cancellation_stops_without_trying_fallback() {
    let fava = test_fava();
    let hash = BlobHash::sha256(b"cancelled blob");
    let fallback_hits = Arc::new(AtomicUsize::new(0));
    let fallback_hits_clone = Arc::clone(&fallback_hits);

    let stalling_server = spawn_raw_server(|mut stream| async move {
        let mut reader = BufReader::new(&mut stream);
        let _ = read_http_head(&mut reader).await;
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 10000\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(b"first-chunk").await;
        let _ = stream.flush().await;
        tokio::time::sleep(Duration::from_secs(30)).await;
    })
    .await;

    let fallback_server = spawn_http_server(move |_req| {
        let fallback_hits_clone = Arc::clone(&fallback_hits_clone);
        async move {
            fallback_hits_clone.fetch_add(1, Ordering::SeqCst);
            HttpResponse::new(200, "OK", b"cancelled blob".to_vec())
        }
    })
    .await;

    let cancel = CancellationToken::new();
    let mut stream = fava
        .blossom_download(hash)
        .servers([stalling_server.url.clone(), fallback_server.url.clone()])
        .cancel_token(cancel.clone())
        .stream()
        .await
        .unwrap();

    // Receive first chunk, then cancel while waiting for next chunk.
    let first = stream.next().await.unwrap().unwrap();
    assert!(matches!(first, DownloadChunk::Data(_)));

    let cancel_trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        cancel_trigger.cancel();
    });

    let second = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .expect("cancelled stream wakes promptly")
        .unwrap();
    assert_eq!(second.unwrap_err(), BlossomError::Cancelled);
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn list_supports_since_until_auth_retry_and_cancellation() {
    let fava = test_fava();
    let signer: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    let pubkey = signer.public_key();
    let hash = BlobHash::sha256(b"listed");

    let seen_targets = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_targets_clone = Arc::clone(&seen_targets);
    let server = spawn_http_server(move |req| {
        let seen_targets_clone = Arc::clone(&seen_targets_clone);
        async move {
            seen_targets_clone.lock().unwrap().push(req.target.clone());
            if req.target.contains("since=100") && req.decode_nostr_auth().is_none() {
                return HttpResponse::new(401, "Unauthorized", "")
                    .header("X-Reason", "List requires auth");
            }
            if let Some(auth) = req.decode_nostr_auth() {
                auth.verify().unwrap();
                assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "list"]));
                assert!(!auth.tags.iter().any(|t| t.kind() == "x"));
            }
            let body = format!(
                r#"[{{"url":"http://example/{h}.jpg","sha256":"{h}","size":6,"type":"image/jpeg","uploaded":150}}]"#,
                h = hash.to_hex()
            );
            HttpResponse::new(200, "OK", body)
        }
    })
    .await;

    // Plain unauthenticated list
    let blobs: Vec<BlobDescriptor> = fava
        .blossom_list(server.url.clone(), pubkey)
        .send()
        .await
        .unwrap();
    assert_eq!(blobs.len(), 1);
    assert_eq!(blobs[0].sha256, hash);
    assert_eq!(blobs[0].mime_type.as_deref(), Some("image/jpeg"));

    // Auth-gated list with since & until while logged out -> Server 401
    let err = fava
        .blossom_list(server.url.clone(), pubkey)
        .since(Timestamp::from_secs(100))
        .until(Timestamp::from_secs(200))
        .send()
        .await
        .unwrap_err();
    assert_eq!(
        err,
        BlossomError::Server {
            server: server.url.clone(),
            status: 401,
            reason: Some("List requires auth".to_owned()),
        }
    );

    // Logged in -> automatic t="list" retry succeeds with query params preserved
    fava.log_in(signer);
    let blobs = fava
        .blossom_list(server.url.clone(), pubkey)
        .since(Timestamp::from_secs(100))
        .until(Timestamp::from_secs(200))
        .send()
        .await
        .unwrap();
    assert_eq!(blobs.len(), 1);

    {
        let targets = seen_targets.lock().unwrap();
        assert_eq!(targets[0], format!("/list/{}", pubkey.to_hex()));
        assert_eq!(
            targets.last().unwrap(),
            &format!("/list/{}?since=100&until=200", pubkey.to_hex())
        );
    }

    // Pre-cancelled list returns Cancelled
    let cancel = CancellationToken::new();
    cancel.cancel();
    let err = fava
        .blossom_list(server.url.clone(), pubkey)
        .cancel_token(cancel)
        .send()
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Cancelled);
}

#[tokio::test]
async fn delete_sends_signed_auth_accepts_200_204_reports_x_reason_and_cancels() {
    let fava = test_fava();
    let signer: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    let pubkey = signer.public_key();
    let hash = BlobHash::sha256(b"delete me");

    // Logged out -> NoSigner
    let dummy_url = ServerUrl::parse("http://127.0.0.1:9").unwrap();
    let err = fava
        .blossom_delete(dummy_url, hash)
        .send()
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Sign(SignError::NoSigner));

    fava.log_in(signer);

    for status in [200u16, 204u16] {
        let server = spawn_http_server(move |req| async move {
            assert_eq!(req.method, "DELETE");
            assert_eq!(req.target, format!("/{}", hash.to_hex()));
            let auth = req.decode_nostr_auth().expect("delete requires Nostr auth");
            auth.verify().unwrap();
            assert_eq!(auth.pubkey, pubkey);
            assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "delete"]));
            assert!(
                auth.tags
                    .iter()
                    .any(|t| t.as_slice() == ["x", &hash.to_hex()])
            );
            HttpResponse::new(status, "OK", "")
        })
        .await;

        fava.blossom_delete(server.url.clone(), hash)
            .send()
            .await
            .unwrap();
    }

    // 403 with X-Reason
    let forbidden = spawn_http_server(|_req| async {
        HttpResponse::new(403, "Forbidden", "").header("X-Reason", "Not blob owner")
    })
    .await;
    let err = fava
        .blossom_delete(forbidden.url.clone(), hash)
        .send()
        .await
        .unwrap_err();
    assert_eq!(
        err,
        BlossomError::Server {
            server: forbidden.url.clone(),
            status: 403,
            reason: Some("Not blob owner".to_owned()),
        }
    );

    // Cancelled delete
    let cancel = CancellationToken::new();
    cancel.cancel();
    let err = fava
        .blossom_delete(forbidden.url.clone(), hash)
        .cancel_token(cancel)
        .send()
        .await
        .unwrap_err();
    assert_eq!(err, BlossomError::Cancelled);
}

#[tokio::test]
async fn empty_blob_upload_and_download_and_path_prefix_work() {
    let fava = test_fava();
    let signer: Arc<dyn Signer> = Arc::new(LocalSigner::generate());
    fava.log_in(signer);

    let empty_hash = BlobHash::sha256(b"");
    let seen_paths = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen_paths_clone = Arc::clone(&seen_paths);

    let server = spawn_http_server(move |req| {
        let seen_paths_clone = Arc::clone(&seen_paths_clone);
        async move {
            seen_paths_clone
                .lock()
                .unwrap()
                .push(format!("{} {}", req.method, req.target));
            if req.method == "PUT" {
                assert!(req.body.is_empty());
                let body = format!(
                    r#"{{"url":"http://example/media/v1/{h}","sha256":"{h}","size":0,"uploaded":1700000000}}"#,
                    h = empty_hash.to_hex()
                );
                HttpResponse::new(200, "OK", body)
            } else {
                HttpResponse::new(200, "OK", Vec::new())
            }
        }
    })
    .await;

    let prefixed = ServerUrl::parse(&format!("{}/media/v1/", server.url.as_str())).unwrap();

    let desc = fava
        .blossom_upload(prefixed.clone(), UploadSource::bytes(Bytes::new()))
        .send()
        .await
        .unwrap();
    assert_eq!(desc.sha256, empty_hash);
    assert_eq!(desc.size, 0);

    let downloaded = fava
        .blossom_download(empty_hash)
        .servers([prefixed])
        .extension("webp")
        .bytes()
        .await
        .unwrap();
    assert!(downloaded.is_empty());

    let paths = seen_paths.lock().unwrap();
    assert_eq!(paths[0], "PUT /media/v1/upload");
    assert_eq!(
        paths[1],
        format!("GET /media/v1/{}.webp", empty_hash.to_hex())
    );
}

#[tokio::test]
async fn upload_invalid_json_returns_invalid_response_and_download_uses_cached_author_servers() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = test_fava_with_relay(&relay);
    let author = TestAccount::new("author");
    fava.log_in(author.signer());

    // Invalid JSON on upload -> InvalidResponse
    let bad_json_server =
        spawn_http_server(|_req| async { HttpResponse::new(200, "OK", "not json") }).await;
    let err = fava
        .blossom_upload(
            bad_json_server.url.clone(),
            UploadSource::bytes(Bytes::from_static(b"abc")),
        )
        .send()
        .await
        .unwrap_err();
    assert!(matches!(err, BlossomError::InvalidResponse { .. }));

    // Cached author kind 10063 resolves without opening any relay subscription!
    let payload = b"cached server list blob".to_vec();
    let hash = BlobHash::sha256(&payload);
    let payload_clone = payload.clone();
    let good_server = spawn_http_server(move |_req| {
        let payload_clone = payload_clone.clone();
        async move { HttpResponse::new(200, "OK", payload_clone) }
    })
    .await;

    fava.publish(ServerList::new().add_server(&good_server.url))
        .start()
        .unwrap();

    // Wait briefly for publication to settle into event cache.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let cached = fava
                .query(
                    fava::Filter::new()
                        .kinds(crate::KIND_SERVER_LIST)
                        .authors(author.public_key()),
                )
                .get()
                .unwrap();
            if !cached.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    let downloaded = fava
        .blossom_download(hash)
        .author(author.public_key())
        .bytes()
        .await
        .unwrap();
    assert_eq!(downloaded.as_ref(), payload.as_slice());
    assert!(
        transport.reqs().is_empty(),
        "cached kind 10063 should not issue any relay REQ"
    );
}
