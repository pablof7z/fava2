use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use bytes::Bytes;
use cucumber::gherkin::Step;
use cucumber::{World, given, then, when};
use fava::{Fava, PreparedRouter, Signer};
use fava_blossom::{
    AuthAction, BlobDescriptor, BlobHash, BlossomError, BlossomUrl, CancellationToken,
    DownloadChunk, FavaBlossom, KIND_AUTH, KIND_SERVER_LIST, ServerFailureKind, ServerList,
    ServerUrl, TransferProgress, UploadSource, auth_event,
};
use fava_event_builder::{EventBuilder, EventBuilderExt};
use fava_live::Live;
use fava_primitives::{Event, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag, Timestamp};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

#[derive(Clone, Default)]
struct NoStore;

impl PublicationStore for NoStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

struct FixedRelay(RelayUrl);

impl fava_routing::Router for FixedRelay {
    fn open(&self, request: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
        let filters = request
            .as_read()
            .map(|read| read.filters().to_vec())
            .unwrap_or_default();
        Box::new(FixedRelayWork(self.0.clone(), filters))
    }
}

struct FixedRelayWork(RelayUrl, Vec<fava_primitives::FilterSnapshot>);

impl fava_routing::RouterWork for FixedRelayWork {
    fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
        fava_routing::RouterObservation {
            destinations: vec![fava_routing::Destination {
                relay: self.0.clone(),
                filters: self.1.clone(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        }
    }
}

fn test_fava() -> Fava {
    let transport = MockTransport::new();
    Fava::builder(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport)),
    )
    .build()
    .unwrap()
}

fn test_fava_with_relay(relay: &RelayUrl) -> (Fava, MockTransport) {
    let transport = MockTransport::new();
    let relay = relay.clone();
    let fava = Fava::builder(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers([PreparedRouter::new(move |_| FixedRelay(relay.clone()))])
    .build()
    .unwrap();
    (fava, transport)
}

#[derive(Debug, Clone)]
struct HttpRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl HttpRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    fn decode_nostr_auth(&self) -> Option<Event> {
        let header = self.header("authorization")?;
        let encoded = header.strip_prefix("Nostr ")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}

struct HttpResponse {
    status: u16,
    reason_phrase: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn new(status: u16, reason_phrase: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            reason_phrase,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    async fn write_to(self, stream: &mut TcpStream) {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.status,
            self.reason_phrase,
            self.body.len()
        );
        for (name, value) in self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes()).await;
        if !self.body.is_empty() {
            let _ = stream.write_all(&self.body).await;
        }
        let _ = stream.flush().await;
    }
}

struct TestHttpServer {
    url: ServerUrl,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for TestHttpServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn spawn_http_server<F, Fut>(handler: F) -> TestHttpServer
where
    F: Fn(HttpRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = HttpResponse> + Send + 'static,
{
    let handler = Arc::new(handler);
    spawn_raw_server(move |mut stream| {
        let handler = Arc::clone(&handler);
        async move {
            if let Ok(req) = read_http_request(&mut stream).await {
                let response = handler(req).await;
                response.write_to(&mut stream).await;
            }
        }
    })
    .await
}

async fn spawn_raw_server<F, Fut>(handler: F) -> TestHttpServer
where
    F: Fn(TcpStream) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = ServerUrl::parse(&format!("http://{addr}")).unwrap();
    let handler = Arc::new(handler);
    let handle = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let handler = Arc::clone(&handler);
            tokio::spawn(async move {
                handler(stream).await;
            });
        }
    });
    TestHttpServer { url, handle }
}

async fn read_http_head(
    reader: &mut BufReader<&mut TcpStream>,
) -> std::io::Result<(String, String, HashMap<String, String>)> {
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).await?;
    if n == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "empty request",
        ));
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or_default().to_owned();

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    Ok((method, target, headers))
}

async fn read_http_request(stream: &mut TcpStream) -> std::io::Result<HttpRequest> {
    let mut reader = BufReader::new(stream);
    let (method, target, headers) = read_http_head(&mut reader).await?;

    let mut body = Vec::new();
    if let Some(len_str) = headers.get("content-length") {
        let len: usize = len_str.parse().unwrap_or(0);
        body.resize(len, 0);
        reader.read_exact(&mut body).await?;
    } else if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        loop {
            let mut size_line = String::new();
            reader.read_line(&mut size_line).await?;
            let size_hex = size_line.trim().split(';').next().unwrap_or("0");
            let size = usize::from_str_radix(size_hex, 16).unwrap_or(0);
            if size == 0 {
                let mut trailer = String::new();
                let _ = reader.read_line(&mut trailer).await;
                break;
            }
            let start = body.len();
            body.resize(start + size, 0);
            reader.read_exact(&mut body[start..]).await?;
            let mut crlf = [0u8; 2];
            reader.read_exact(&mut crlf).await?;
        }
    }

    Ok(HttpRequest {
        method,
        target,
        headers,
        body,
    })
}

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

fn account(name: &str) -> TestAccount {
    TestAccount::new(name)
}

fn table_strings(step: &Step) -> Vec<String> {
    step.table
        .as_ref()
        .expect("step requires a table")
        .rows
        .iter()
        .map(|row| {
            let [cell] = row.as_slice() else {
                panic!("table must have one value per row");
            };
            cell.clone()
        })
        .collect()
}

fn table_servers(step: &Step) -> Vec<ServerUrl> {
    table_strings(step)
        .into_iter()
        .map(|s| ServerUrl::parse(&s).expect("valid server URL"))
        .collect()
}

fn parse_tag(raw: &str) -> Tag {
    let values: Vec<String> = serde_json::from_str(raw).expect("tag must be JSON string array");
    Tag::parse(values).expect("valid tag")
}

async fn wait_for_servers(live: &Live<Option<ServerList>>, expected: &[ServerUrl]) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let current = live.snapshot().as_ref().as_ref().map(ServerList::servers);
            if current.as_deref() == Some(expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("live server list reached expected state");
}

#[derive(Default, World)]
struct W {
    fava: Option<Fava>,
    relay: Option<RelayUrl>,
    transport: Option<MockTransport>,
    sub_id: Option<String>,

    // ServerList state
    existing_event: Option<Event>,
    server_list: ServerList,
    finalized_server_list: Option<Event>,
    live_servers: Option<Live<Option<ServerList>>>,

    // Auth draft state
    auth_hash: Option<BlobHash>,
    auth_expiration: Option<Timestamp>,
    auth_drafts: HashMap<String, Event>,

    // HTTP test servers & telemetry
    servers: HashMap<String, TestHttpServer>,
    request_order: Arc<Mutex<Vec<String>>>,
    request_counts: HashMap<String, Arc<AtomicUsize>>,
    captured_requests: HashMap<String, Arc<Mutex<Vec<HttpRequest>>>>,
    stall_notifiers: HashMap<String, Arc<Notify>>,

    // Upload state
    upload_expected_hash: Option<BlobHash>,
    upload_expected_size: Option<u64>,
    upload_result: Option<Result<BlobDescriptor, BlossomError>>,
    upload_progress: Vec<TransferProgress>,

    // Download state
    download_expected_bytes: Option<Vec<u8>>,
    download_result: Option<Result<Bytes, BlossomError>>,
    download_progress: Vec<TransferProgress>,
    download_resets: Vec<ServerUrl>,

    // List & delete state
    list_result: Option<Result<Vec<BlobDescriptor>, BlossomError>>,
    delete_result: Option<Result<(), BlossomError>>,
}

impl fmt::Debug for W {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("W")
            .field("servers", &self.servers.keys().collect::<Vec<_>>())
            .field("upload_result", &self.upload_result)
            .field("download_result", &self.download_result)
            .field("list_result", &self.list_result)
            .field("delete_result", &self.delete_result)
            .finish()
    }
}

impl W {
    fn fava(&self) -> &Fava {
        self.fava.as_ref().expect("initialize fava first")
    }

    fn server_url(&self, name: &str) -> ServerUrl {
        self.servers
            .get(name)
            .unwrap_or_else(|| panic!("unknown server {name}"))
            .url
            .clone()
    }

    fn register_server(&mut self, name: &str, server: TestHttpServer) {
        self.servers.insert(name.to_owned(), server);
    }
}

// ---------- Server list steps ----------

#[given(
    expr = "an existing event by {word} with content {string}, unrelated tag {string}, and server {string}"
)]
fn existing_event_for_server_list(
    w: &mut W,
    author: String,
    content: String,
    tag_json: String,
    server: String,
) {
    let event = EventBuilder::new()
        .kind(KIND_TEXT_NOTE)
        .set_content(content)
        .tag(parse_tag(&tag_json))
        .tag(Tag::custom("server", [server]))
        .finalize(account(&author).public_key())
        .unwrap();
    w.existing_event = Some(event);
}

#[when("a server list starts from that event")]
fn server_list_from_event(w: &mut W) {
    let event = w.existing_event.as_ref().expect("define existing event");
    w.server_list = ServerList::from(event);
}

#[when(expr = "the server list adds {string}")]
fn server_list_add(w: &mut W, url: String) {
    let parsed = ServerUrl::parse(&url).unwrap();
    w.server_list = std::mem::take(&mut w.server_list).add_server(&parsed);
}

#[when(expr = "the server list removes {string}")]
fn server_list_remove(w: &mut W, url: String) {
    let parsed = ServerUrl::parse(&url).unwrap();
    w.server_list = std::mem::take(&mut w.server_list).remove_server(&parsed);
}

#[when(expr = "the server list is finalized for {word}")]
fn server_list_finalize(w: &mut W, author: String) {
    let event = EventBuilder::from(w.server_list.clone())
        .finalize(account(&author).public_key())
        .unwrap();
    w.finalized_server_list = Some(event);
}

#[then(expr = "the finalized server list event has kind {int}")]
fn assert_server_list_kind(w: &mut W, kind: u16) {
    let event = w
        .finalized_server_list
        .as_ref()
        .expect("finalize server list first");
    assert_eq!(event.kind, kind);
}

#[then("the finalized server list servers are")]
fn assert_finalized_servers(w: &mut W, step: &Step) {
    let event = w
        .finalized_server_list
        .as_ref()
        .expect("finalize server list first");
    let list = ServerList::from(event);
    assert_eq!(list.servers(), table_servers(step));
}

#[then(expr = "the finalized server list event keeps content {string} and tag {string}")]
fn assert_server_list_preserves_unknowns(w: &mut W, content: String, tag_json: String) {
    let event = w
        .finalized_server_list
        .as_ref()
        .expect("finalize server list first");
    let expected_tag = parse_tag(&tag_json);
    assert_eq!(event.content, content);
    assert!(
        event
            .tags
            .iter()
            .any(|tag| tag.as_slice() == expected_tag.as_slice()),
        "expected unrelated tag {expected_tag:?} to survive"
    );
}

#[given(expr = "a fava instance connected to mock relay {string}")]
fn fava_with_mock_relay(w: &mut W, relay_url: String) {
    let relay = RelayUrl::parse(&relay_url).unwrap();
    let (fava, transport) = test_fava_with_relay(&relay);
    w.fava = Some(fava);
    w.relay = Some(relay);
    w.transport = Some(transport);
}

#[given(expr = "a fava instance logged in as {word}")]
fn fava_logged_in(w: &mut W, name: String) {
    let fava = test_fava();
    fava.log_in(account(&name).signer());
    w.fava = Some(fava);
}

#[when(expr = "a live blossom server list is opened for {word}")]
async fn open_live_server_list(w: &mut W, author: String) {
    let live = w
        .fava()
        .blossom_servers(account(&author).public_key())
        .start()
        .live();
    let transport = w.transport.as_ref().expect("mock transport required");
    tokio::time::timeout(Duration::from_secs(3), async {
        while transport.reqs().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("blossom_servers issued a REQ");
    let (_, sub_id, filters) = transport.reqs().remove(0);
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].kinds, Some(BTreeSet::from([KIND_SERVER_LIST])));
    assert_eq!(
        filters[0].authors,
        Some(BTreeSet::from([account(&author).public_key()]))
    );
    w.sub_id = Some(sub_id);
    w.live_servers = Some(live);
}

#[when(expr = "the relay delivers a kind 10063 event for {word} at {int} with servers")]
async fn relay_delivers_server_list(w: &mut W, author: String, created_at: u64, step: &Step) {
    let mut list = ServerList::new().created_at(Timestamp::from_secs(created_at));
    for server in table_servers(step) {
        list = list.add_server(&server);
    }
    let event = account(&author).signer().sign(list).await.unwrap();
    let relay = w.relay.as_ref().expect("relay required");
    w.transport
        .as_ref()
        .expect("transport required")
        .relay(relay)
        .push(event)
        .await;
}

#[then("the live blossom server list shows")]
async fn assert_live_servers(w: &mut W, step: &Step) {
    let live = w.live_servers.as_ref().expect("open live server list");
    wait_for_servers(live, &table_servers(step)).await;
}

#[when("the live blossom server list is dropped")]
fn drop_live_server_list(w: &mut W) {
    w.live_servers = None;
}

#[then("the mock relay subscription is closed")]
async fn assert_relay_subscription_closed(w: &mut W) {
    let transport = w.transport.as_ref().expect("transport required");
    let sub_id = w.sub_id.as_ref().expect("sub_id recorded");
    tokio::time::timeout(Duration::from_secs(3), async {
        while !transport.closed(sub_id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("dropping live server list closed its subscription");
}

#[when(expr = "{word} publishes a server list containing")]
fn publish_server_list(w: &mut W, _author: String, step: &Step) {
    let mut list = ServerList::new();
    for server in table_servers(step) {
        list = list.add_server(&server);
    }
    w.fava()
        .publish(list)
        .only_on_relays([RelayUrl::parse("wss://relay.example").unwrap()])
        .start()
        .unwrap();
}

#[then(expr = "opening a live blossom server list for {word} shows")]
async fn open_and_wait_live_servers(w: &mut W, author: String, step: &Step) {
    let live = w
        .fava()
        .blossom_servers(account(&author).public_key())
        .start()
        .live();
    wait_for_servers(&live, &table_servers(step)).await;
}

// ---------- Auth draft & Upload steps ----------

#[given(expr = "a blob payload {string} and expiration timestamp {int}")]
fn auth_payload_and_expiration(w: &mut W, payload: String, expiration: u64) {
    w.auth_hash = Some(BlobHash::sha256(payload.as_bytes()));
    w.auth_expiration = Some(Timestamp::from_secs(expiration));
}

#[when("kind 24242 authorization drafts are built for upload, get, list, and delete")]
fn build_auth_drafts(w: &mut W) {
    let hash = w.auth_hash.expect("set auth payload first");
    let exp = w.auth_expiration.expect("set auth expiration first");
    let author = account("alice").public_key();
    let actions = [
        ("upload", AuthAction::Upload(hash)),
        ("get", AuthAction::Get(hash)),
        ("list", AuthAction::List),
        ("delete", AuthAction::Delete(hash)),
    ];
    w.auth_drafts.clear();
    for (label, action) in actions {
        let finalized = auth_event(action, exp).finalize(author).unwrap();
        w.auth_drafts.insert(label.to_owned(), finalized);
    }
}

#[then(expr = "every authorization draft has kind 24242 and expiration {string}")]
fn assert_auth_kind_and_expiration(w: &mut W, expiration: String) {
    assert_eq!(w.auth_drafts.len(), 4);
    for (label, event) in &w.auth_drafts {
        assert_eq!(event.kind, KIND_AUTH, "{label} draft kind");
        assert!(
            event
                .tags
                .iter()
                .any(|t| t.as_slice() == ["expiration", expiration.as_str()]),
            "{label} draft missing expiration {expiration}"
        );
    }
}

#[then("the upload, get, and delete drafts carry their verb tag and matching x hash tag")]
fn assert_auth_hash_actions(w: &mut W) {
    let expected_hex = w.auth_hash.expect("auth hash").to_hex();
    for verb in ["upload", "get", "delete"] {
        let event = w.auth_drafts.get(verb).expect("draft present");
        assert!(
            event.tags.iter().any(|t| t.as_slice() == ["t", verb]),
            "{verb} missing t tag"
        );
        assert!(
            event
                .tags
                .iter()
                .any(|t| t.as_slice() == ["x", expected_hex.as_str()]),
            "{verb} missing x tag"
        );
    }
}

#[then(expr = "the list draft carries verb tag {string} and no x hash tag")]
fn assert_auth_list_action(w: &mut W, verb: String) {
    let event = w.auth_drafts.get("list").expect("list draft");
    assert!(
        event
            .tags
            .iter()
            .any(|t| t.as_slice() == ["t", verb.as_str()])
    );
    assert!(
        !event
            .tags
            .iter()
            .any(|t| t.as_slice().first().map(String::as_str) == Some("x"))
    );
}

#[given("a loopback Blossom upload server accepting authenticated PUT uploads")]
async fn spawn_upload_server(w: &mut W) {
    let captured = Arc::new(Mutex::new(Vec::<HttpRequest>::new()));
    let captured_clone = Arc::clone(&captured);
    let server = spawn_http_server(move |req| {
        let captured_clone = Arc::clone(&captured_clone);
        async move {
            let hash = BlobHash::sha256(&req.body);
            let host = req.header("host").unwrap_or("127.0.0.1").to_owned();
            let server_url = ServerUrl::parse(&format!("http://{host}")).unwrap();
            let body = descriptor_json(
                &server_url,
                hash,
                req.body.len(),
                req.header("content-type"),
            );
            captured_clone.lock().unwrap().push(req);
            HttpResponse::new(200, "OK", body).header("Content-Type", "application/json")
        }
    })
    .await;
    w.captured_requests.insert("upload".to_owned(), captured);
    w.register_server("upload", server);
}

#[when(expr = "{word} uploads in-memory bytes {string} as {string} with progress tracking")]
async fn upload_memory_bytes(w: &mut W, _author: String, payload: String, mime: String) {
    let data = Bytes::from(payload.into_bytes());
    let expected_hash = BlobHash::sha256(&data);
    let expected_size = data.len() as u64;
    let progress = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let progress_clone = Arc::clone(&progress);
    let result = w
        .fava()
        .blossom_upload(w.server_url("upload"), UploadSource::bytes(data))
        .content_type(mime)
        .on_progress(move |p| {
            progress_clone.lock().unwrap().push(p);
        })
        .send()
        .await;
    w.upload_expected_hash = Some(expected_hash);
    w.upload_expected_size = Some(expected_size);
    w.upload_progress = progress.lock().unwrap().clone();
    w.upload_result = Some(result);
}

#[when(expr = "{word} uploads a {int} KiB file as {string} with progress tracking")]
async fn upload_file_kib(w: &mut W, _author: String, kib: usize, mime: String) {
    let size = kib * 1024;
    let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    let expected_hash = BlobHash::sha256(&data);
    let temp_dir = tempfile::tempdir().unwrap();
    let path = temp_dir.path().join("blob.bin");
    std::fs::write(&path, &data).unwrap();

    let progress = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let progress_clone = Arc::clone(&progress);
    let result = w
        .fava()
        .blossom_upload(w.server_url("upload"), UploadSource::file(&path))
        .content_type(mime)
        .on_progress(move |p| {
            progress_clone.lock().unwrap().push(p);
        })
        .send()
        .await;
    w.upload_expected_hash = Some(expected_hash);
    w.upload_expected_size = Some(size as u64);
    w.upload_progress = progress.lock().unwrap().clone();
    w.upload_result = Some(result);
}

#[then(expr = "the upload succeeds with matching sha256, size, and mime type {string}")]
fn assert_upload_succeeded(w: &mut W, mime: String) {
    let descriptor = w
        .upload_result
        .as_ref()
        .expect("run upload first")
        .as_ref()
        .expect("upload should succeed");
    assert_eq!(descriptor.sha256, w.upload_expected_hash.unwrap());
    assert_eq!(descriptor.size, w.upload_expected_size.unwrap());
    assert_eq!(descriptor.mime_type.as_deref(), Some(mime.as_str()));
}

#[then(
    expr = "the upload server received a verified kind 24242 upload auth event signed by {word}"
)]
fn assert_upload_auth(w: &mut W, author: String) {
    let requests = w
        .captured_requests
        .get("upload")
        .expect("upload requests captured")
        .lock()
        .unwrap();
    let req = requests.last().expect("at least one upload request");
    assert_eq!(req.method, "PUT");
    assert_eq!(req.target, "/upload");
    let auth = req.decode_nostr_auth().expect("Nostr auth header present");
    auth.verify().expect("valid auth signature");
    assert_eq!(auth.kind, KIND_AUTH);
    assert_eq!(auth.pubkey, account(&author).public_key());
    let expected_hex = w.upload_expected_hash.unwrap().to_hex();
    assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "upload"]));
    assert!(
        auth.tags
            .iter()
            .any(|t| t.as_slice() == ["x", expected_hex.as_str()])
    );
}

#[then("upload progress reached the full payload size")]
fn assert_upload_progress_complete(w: &mut W) {
    let total = w.upload_expected_size.unwrap();
    assert!(!w.upload_progress.is_empty());
    let last = w.upload_progress.last().unwrap();
    assert_eq!(last.transferred, total);
    assert_eq!(last.total, Some(total));
}

#[then("upload progress reported multiple monotonic chunks up to the full payload size")]
fn assert_upload_progress_multi_chunk(w: &mut W) {
    let total = w.upload_expected_size.unwrap();
    assert!(
        w.upload_progress.len() >= 3,
        "expected >= 3 chunks for file upload, got {}",
        w.upload_progress.len()
    );
    let mut prev = 0;
    for p in &w.upload_progress {
        assert!(p.transferred > prev);
        assert_eq!(p.total, Some(total));
        prev = p.transferred;
    }
    assert_eq!(prev, total);
}

#[given("a stalled loopback Blossom upload server")]
async fn spawn_stalled_upload_server(w: &mut W) {
    let first_chunk = Arc::new(Notify::new());
    let first_chunk_clone = Arc::clone(&first_chunk);
    let server = spawn_raw_server(move |mut stream| {
        let first_chunk_clone = Arc::clone(&first_chunk_clone);
        async move {
            let mut reader = BufReader::new(&mut stream);
            let _ = read_http_head(&mut reader).await;
            let mut buf = [0u8; 1024];
            let _ = reader.read(&mut buf).await;
            first_chunk_clone.notify_one();
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    })
    .await;
    w.stall_notifiers.insert("upload".to_owned(), first_chunk);
    w.register_server("upload", server);
}

#[when(expr = "{word} starts a streaming upload and cancels its token mid-transfer")]
async fn upload_and_cancel(w: &mut W, _author: String) {
    let (mut writer, reader) = tokio::io::duplex(4096);
    let total = 256 * 1024u64;
    let fake_hash = BlobHash::sha256(b"stalled-upload");
    let cancel = CancellationToken::new();
    let first_chunk = Arc::clone(w.stall_notifiers.get("upload").unwrap());
    let cancel_clone = cancel.clone();

    tokio::spawn(async move {
        let _ = writer.write_all(&vec![0x5Au8; 4096]).await;
        first_chunk.notified().await;
        cancel_clone.cancel();
        let _writer_hold = writer;
        tokio::time::sleep(Duration::from_secs(5)).await;
    });

    let result = tokio::time::timeout(
        Duration::from_secs(3),
        w.fava()
            .blossom_upload(
                w.server_url("upload"),
                UploadSource::reader(reader, fake_hash, total),
            )
            .cancel_token(cancel)
            .send(),
    )
    .await
    .expect("cancelled upload finishes promptly");

    w.upload_result = Some(result);
}

#[then("the upload fails as cancelled")]
fn assert_upload_cancelled(w: &mut W) {
    assert_eq!(w.upload_result, Some(Err(BlossomError::Cancelled)));
}

// ---------- Download & fallback steps ----------

#[given(expr = "a loopback Blossom server serving a {int} KiB blob in multiple chunks")]
async fn spawn_chunked_download_server(w: &mut W, kib: usize) {
    let size = kib * 1024;
    let data: Vec<u8> = (0..size).map(|i| ((i * 13) % 256) as u8).collect();
    let payload = data.clone();
    let server = spawn_raw_server(move |mut stream| {
        let payload = payload.clone();
        async move {
            let mut reader = BufReader::new(&mut stream);
            let _ = read_http_head(&mut reader).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            for chunk in payload.chunks(32 * 1024) {
                let _ = stream.write_all(chunk).await;
                let _ = stream.flush().await;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    })
    .await;
    w.download_expected_bytes = Some(data);
    w.register_server("chunked", server);
}

#[when("the caller streams that blob by hash from the server with progress tracking")]
async fn stream_chunked_download(w: &mut W) {
    let expected = w.download_expected_bytes.as_ref().unwrap();
    let hash = BlobHash::sha256(expected);
    let progress = Arc::new(Mutex::new(Vec::<TransferProgress>::new()));
    let progress_clone = Arc::clone(&progress);
    let mut stream = w
        .fava()
        .blossom_download(hash)
        .servers([w.server_url("chunked")])
        .on_progress(move |p| {
            progress_clone.lock().unwrap().push(p);
        })
        .stream()
        .await
        .unwrap();

    let mut buf = Vec::new();
    while let Some(item) = stream.next().await {
        match item.unwrap() {
            DownloadChunk::Data(chunk) => buf.extend_from_slice(&chunk),
            DownloadChunk::Reset { .. } => buf.clear(),
        }
    }
    w.download_progress = progress.lock().unwrap().clone();
    w.download_result = Some(Ok(Bytes::from(buf)));
}

#[then("the streamed bytes match the expected blob and SHA-256")]
fn assert_streamed_bytes_match(w: &mut W) {
    let expected = w.download_expected_bytes.as_ref().unwrap();
    let actual = w
        .download_result
        .as_ref()
        .expect("download executed")
        .as_ref()
        .expect("download succeeded");
    assert_eq!(actual.as_ref(), expected.as_slice());
    assert_eq!(BlobHash::sha256(actual), BlobHash::sha256(expected));
}

#[then("download progress advanced monotonically across multiple chunks to the full blob size")]
fn assert_download_progress_monotonic(w: &mut W) {
    let expected_len = w.download_expected_bytes.as_ref().unwrap().len() as u64;
    assert!(
        w.download_progress.len() >= 2,
        "expected >= 2 progress updates, got {}",
        w.download_progress.len()
    );
    let mut prev = 0;
    for p in &w.download_progress {
        assert!(p.transferred > prev);
        assert_eq!(p.total, Some(expected_len));
        prev = p.transferred;
    }
    assert_eq!(prev, expected_len);
}

#[given(expr = "a loopback server {string} returning HTTP {int}")]
async fn spawn_status_server(w: &mut W, name: String, status: u16) {
    let order = Arc::clone(&w.request_order);
    let count = Arc::new(AtomicUsize::new(0));
    let count_clone = Arc::clone(&count);
    let label = name.clone();
    let server = spawn_http_server(move |_req| {
        let order = Arc::clone(&order);
        let count_clone = Arc::clone(&count_clone);
        let label = label.clone();
        async move {
            count_clone.fetch_add(1, Ordering::SeqCst);
            order.lock().unwrap().push(label);
            HttpResponse::new(status, "Error", "")
        }
    })
    .await;
    w.request_counts.insert(name.clone(), count);
    w.register_server(&name, server);
}

#[given(expr = "a loopback server {string} serving the authentic blob {string}")]
async fn spawn_authentic_server(w: &mut W, name: String, payload: String) {
    let order = Arc::clone(&w.request_order);
    let count = Arc::new(AtomicUsize::new(0));
    let count_clone = Arc::clone(&count);
    let label = name.clone();
    let body = payload.into_bytes();
    let server = spawn_http_server(move |_req| {
        let order = Arc::clone(&order);
        let count_clone = Arc::clone(&count_clone);
        let label = label.clone();
        let body = body.clone();
        async move {
            count_clone.fetch_add(1, Ordering::SeqCst);
            order.lock().unwrap().push(label);
            HttpResponse::new(200, "OK", body)
        }
    })
    .await;
    w.request_counts.insert(name.clone(), count);
    w.register_server(&name, server);
}

#[given(expr = "a loopback server {string} serving corrupted bytes for the blob {string}")]
async fn spawn_corrupt_server(w: &mut W, name: String, payload: String) {
    let order = Arc::clone(&w.request_order);
    let count = Arc::new(AtomicUsize::new(0));
    let count_clone = Arc::clone(&count);
    let label = name.clone();
    let corrupt = format!("CORRUPTED:{payload}").into_bytes();
    let server = spawn_http_server(move |_req| {
        let order = Arc::clone(&order);
        let count_clone = Arc::clone(&count_clone);
        let label = label.clone();
        let corrupt = corrupt.clone();
        async move {
            count_clone.fetch_add(1, Ordering::SeqCst);
            order.lock().unwrap().push(label);
            HttpResponse::new(200, "OK", corrupt)
        }
    })
    .await;
    w.request_counts.insert(name.clone(), count);
    w.register_server(&name, server);
}

#[given(expr = "the mock relay holds {word}'s kind 10063 list pointing to {string}")]
async fn seed_author_server_list(w: &mut W, author: String, server_name: String) {
    let target_url = w.server_url(&server_name);
    let event = account(&author)
        .signer()
        .sign(
            ServerList::new()
                .add_server(&target_url)
                .created_at(Timestamp::from_secs(100)),
        )
        .await
        .unwrap();
    let relay = w.relay.as_ref().expect("relay required");
    w.transport
        .as_ref()
        .expect("transport required")
        .relay(relay)
        .store([event]);
}

#[when(
    expr = "the caller downloads the blob from a BlossomUrl on {string} with explicit hint {string} and author {word}"
)]
async fn download_fallback_chain(w: &mut W, url_srv: String, hint_srv: String, author: String) {
    let hash = BlobHash::sha256(b"fallback-payload");
    let blossom_url = BlossomUrl::new(w.server_url(&url_srv), hash, Some("bin".to_owned()));
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        w.fava()
            .blossom_download(blossom_url)
            .servers([w.server_url(&hint_srv)])
            .author(account(&author).public_key())
            .bytes(),
    )
    .await
    .expect("fallback download completed");
    w.download_result = Some(result);
}

#[then(expr = "the download succeeds with {string}")]
fn assert_download_succeeded_with(w: &mut W, expected: String) {
    let actual = w
        .download_result
        .as_ref()
        .expect("download ran")
        .as_ref()
        .expect("download should succeed");
    assert_eq!(actual.as_ref(), expected.as_bytes());
}

#[then(expr = "server request order was {string}, {string}, {string}")]
fn assert_request_order(w: &mut W, first: String, second: String, third: String) {
    let actual = w.request_order.lock().unwrap().clone();
    assert_eq!(actual, vec![first, second, third]);
}

#[when(expr = "the caller streams the blob for {string} from {string} then {string}")]
async fn stream_two_servers(w: &mut W, payload: String, first: String, second: String) {
    let hash = BlobHash::sha256(payload.as_bytes());
    let mut stream = w
        .fava()
        .blossom_download(hash)
        .servers([w.server_url(&first), w.server_url(&second)])
        .stream()
        .await
        .unwrap();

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
    w.download_resets = resets;
    w.download_result = Some(Ok(Bytes::from(buf)));
}

#[then(expr = "the stream emitted a reset to {string} before delivering {string}")]
fn assert_stream_reset_and_delivered(w: &mut W, server_name: String, expected: String) {
    assert_eq!(w.download_resets, vec![w.server_url(&server_name)]);
    assert_download_succeeded_with(w, expected);
}

#[when(expr = "the caller collects the blob for {string} from {string} then {string}")]
async fn collect_two_servers(w: &mut W, payload: String, first: String, second: String) {
    let hash = BlobHash::sha256(payload.as_bytes());
    let result = w
        .fava()
        .blossom_download(hash)
        .servers([w.server_url(&first), w.server_url(&second)])
        .bytes()
        .await;
    w.download_result = Some(result);
}

#[then("the download fails with all servers failed recording hash mismatch for both servers")]
fn assert_all_servers_hash_mismatch(w: &mut W) {
    let err = w
        .download_result
        .as_ref()
        .expect("download ran")
        .as_ref()
        .expect_err("download should fail");
    match err {
        BlossomError::AllServersFailed(failures) => {
            assert_eq!(failures.len(), 2);
            for failure in failures {
                assert!(
                    matches!(failure.kind, ServerFailureKind::HashMismatch { .. }),
                    "expected HashMismatch, got {:?}",
                    failure.kind
                );
            }
        }
        other => panic!("expected AllServersFailed, got {other:?}"),
    }
}

#[given(expr = "a loopback server {string} requiring kind 24242 get auth for the blob {string}")]
async fn spawn_gated_download_server(w: &mut W, name: String, payload: String) {
    let captured = Arc::new(Mutex::new(Vec::<HttpRequest>::new()));
    let captured_clone = Arc::clone(&captured);
    let body = payload.into_bytes();
    let expected_hash = BlobHash::sha256(&body);
    let server = spawn_http_server(move |req| {
        let captured_clone = Arc::clone(&captured_clone);
        let body = body.clone();
        async move {
            let auth = req.decode_nostr_auth();
            captured_clone.lock().unwrap().push(req);
            if let Some(event) = auth
                && event.verify().is_ok()
                && event.kind == KIND_AUTH
                && event.tags.iter().any(|t| t.as_slice() == ["t", "get"])
                && event
                    .tags
                    .iter()
                    .any(|t| t.as_slice() == ["x", expected_hash.to_hex().as_str()])
            {
                HttpResponse::new(200, "OK", body)
            } else {
                HttpResponse::new(401, "Unauthorized", "").header("X-Reason", "Auth required")
            }
        }
    })
    .await;
    w.captured_requests.insert(name.clone(), captured);
    w.register_server(&name, server);
}

#[when(expr = "the caller collects the blob for {string} from {string}")]
async fn collect_single_server(w: &mut W, payload: String, server_name: String) {
    let hash = BlobHash::sha256(payload.as_bytes());
    let result = w
        .fava()
        .blossom_download(hash)
        .servers([w.server_url(&server_name)])
        .bytes()
        .await;
    w.download_result = Some(result);
}

#[then(
    expr = "{string} received an unauthenticated GET followed by a verified kind 24242 get auth signed by {word}"
)]
fn assert_gated_get_sequence(w: &mut W, server_name: String, author: String) {
    let requests = w
        .captured_requests
        .get(&server_name)
        .unwrap()
        .lock()
        .unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].header("authorization").is_none());
    let auth = requests[1]
        .decode_nostr_auth()
        .expect("retry carried Nostr auth");
    auth.verify().expect("valid signature");
    assert_eq!(auth.kind, KIND_AUTH);
    assert_eq!(auth.pubkey, account(&author).public_key());
    assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "get"]));
}

#[given(expr = "a stalled loopback server {string} for the blob {string}")]
async fn spawn_stalled_download_server(w: &mut W, name: String, _payload: String) {
    let server = spawn_raw_server(|mut stream| async move {
        let mut reader = BufReader::new(&mut stream);
        let _ = read_http_head(&mut reader).await;
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 65536\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(b"initial-chunk").await;
        let _ = stream.flush().await;
        tokio::time::sleep(Duration::from_secs(30)).await;
    })
    .await;
    w.register_server(&name, server);
}

#[when(
    expr = "the caller starts streaming {string} from {string} then {string} and cancels mid-stream"
)]
async fn download_and_cancel_midstream(
    w: &mut W,
    payload: String,
    primary: String,
    backup: String,
) {
    let hash = BlobHash::sha256(payload.as_bytes());
    let cancel = CancellationToken::new();
    let mut stream = w
        .fava()
        .blossom_download(hash)
        .servers([w.server_url(&primary), w.server_url(&backup)])
        .cancel_token(cancel.clone())
        .stream()
        .await
        .unwrap();

    // Receive initial chunk, then cancel before the next chunk arrives.
    let first = stream.next().await.expect("first chunk").unwrap();
    assert!(matches!(first, DownloadChunk::Data(_)));
    cancel.cancel();

    let next = tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .expect("cancelled download stops promptly")
        .expect("yields cancellation error");
    w.download_result = Some(match next {
        Ok(_) => panic!("expected Cancelled error after cancellation"),
        Err(err) => Err(err),
    });
}

#[then("the download fails as cancelled")]
fn assert_download_cancelled(w: &mut W) {
    assert_eq!(w.download_result, Some(Err(BlossomError::Cancelled)));
}

#[then(expr = "{string} received {int} requests")]
fn assert_server_hit_count(w: &mut W, name: String, expected: usize) {
    let count = w
        .request_counts
        .get(&name)
        .expect("request count tracked")
        .load(Ordering::SeqCst);
    assert_eq!(count, expected);
}

// ---------- List & Delete steps ----------

#[given(
    expr = "a loopback Blossom list server requiring kind 24242 list auth and returning {int} blobs for {word}"
)]
async fn spawn_list_server(w: &mut W, count: usize, _author: String) {
    let captured = Arc::new(Mutex::new(Vec::<HttpRequest>::new()));
    let captured_clone = Arc::clone(&captured);
    let server = spawn_http_server(move |req| {
        let captured_clone = Arc::clone(&captured_clone);
        async move {
            let auth = req.decode_nostr_auth();
            let host = req.header("host").unwrap_or("127.0.0.1").to_owned();
            let server_url = ServerUrl::parse(&format!("http://{host}")).unwrap();
            captured_clone.lock().unwrap().push(req);
            if let Some(event) = auth
                && event.verify().is_ok()
                && event.kind == KIND_AUTH
                && event.tags.iter().any(|t| t.as_slice() == ["t", "list"])
            {
                let items: Vec<String> = (0..count)
                    .map(|idx| {
                        let data = format!("listed-blob-{idx}");
                        descriptor_json(
                            &server_url,
                            BlobHash::sha256(data.as_bytes()),
                            data.len(),
                            Some("text/plain"),
                        )
                    })
                    .collect();
                let body = format!("[{}]", items.join(","));
                HttpResponse::new(200, "OK", body).header("Content-Type", "application/json")
            } else {
                HttpResponse::new(401, "Unauthorized", "")
            }
        }
    })
    .await;
    w.captured_requests.insert("list".to_owned(), captured);
    w.register_server("list", server);
}

#[when(expr = "{word} lists blobs on that server with since {int} and until {int}")]
async fn run_blossom_list(w: &mut W, author: String, since: u64, until: u64) {
    let pubkey: PublicKey = account(&author).public_key();
    let result = w
        .fava()
        .blossom_list(w.server_url("list"), pubkey)
        .since(Timestamp::from_secs(since))
        .until(Timestamp::from_secs(until))
        .send()
        .await;
    w.list_result = Some(result);
}

#[then(expr = "the list request succeeds with {int} descriptors")]
fn assert_list_succeeded(w: &mut W, count: usize) {
    let descriptors = w
        .list_result
        .as_ref()
        .expect("list ran")
        .as_ref()
        .expect("list succeeded");
    assert_eq!(descriptors.len(), count);
}

#[then(
    expr = "the list server received since={int} and until={int} and a verified kind 24242 list auth signed by {word}"
)]
fn assert_list_request_and_auth(w: &mut W, since: u64, until: u64, author: String) {
    let requests = w.captured_requests.get("list").unwrap().lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].header("authorization").is_none());
    let authed = &requests[1];
    assert!(
        authed.target.contains(&format!("since={since}")),
        "target {} missing since={since}",
        authed.target
    );
    assert!(
        authed.target.contains(&format!("until={until}")),
        "target {} missing until={until}",
        authed.target
    );
    let auth = authed.decode_nostr_auth().expect("list auth header");
    auth.verify().expect("valid signature");
    assert_eq!(auth.kind, KIND_AUTH);
    assert_eq!(auth.pubkey, account(&author).public_key());
    assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "list"]));
}

#[given("a loopback Blossom delete server accepting authenticated DELETE requests")]
async fn spawn_delete_server(w: &mut W) {
    let captured = Arc::new(Mutex::new(Vec::<HttpRequest>::new()));
    let captured_clone = Arc::clone(&captured);
    let server = spawn_http_server(move |req| {
        let captured_clone = Arc::clone(&captured_clone);
        async move {
            captured_clone.lock().unwrap().push(req);
            HttpResponse::new(200, "OK", "")
        }
    })
    .await;
    w.captured_requests.insert("delete".to_owned(), captured);
    w.register_server("delete", server);
}

#[when(expr = "{word} deletes the blob {string} on that server")]
async fn run_blossom_delete(w: &mut W, _author: String, payload: String) {
    let hash = BlobHash::sha256(payload.as_bytes());
    let result = w
        .fava()
        .blossom_delete(w.server_url("delete"), hash)
        .send()
        .await;
    w.delete_result = Some(result);
}

#[then("the delete request succeeds")]
fn assert_delete_succeeded(w: &mut W) {
    assert_eq!(w.delete_result, Some(Ok(())));
}

#[then(
    expr = "the delete server received a verified kind 24242 delete auth signed by {word} for {string}"
)]
fn assert_delete_auth(w: &mut W, author: String, payload: String) {
    let expected_hex = BlobHash::sha256(payload.as_bytes()).to_hex();
    let requests = w.captured_requests.get("delete").unwrap().lock().unwrap();
    assert_eq!(requests.len(), 1);
    let req = &requests[0];
    assert_eq!(req.method, "DELETE");
    assert_eq!(req.target, format!("/{expected_hex}"));
    let auth = req.decode_nostr_auth().expect("delete auth header");
    auth.verify().expect("valid signature");
    assert_eq!(auth.kind, KIND_AUTH);
    assert_eq!(auth.pubkey, account(&author).public_key());
    assert!(auth.tags.iter().any(|t| t.as_slice() == ["t", "delete"]));
    assert!(
        auth.tags
            .iter()
            .any(|t| t.as_slice() == ["x", expected_hex.as_str()])
    );
}

#[tokio::main]
async fn main() {
    let dir =
        std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("tests/features");
    W::cucumber().fail_on_skipped().run_and_exit(dir).await;
}
