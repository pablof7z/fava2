mod auth_tests;
mod http_tests;
mod server_list_tests;
mod types_tests;

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::sync::Arc;

use base64::Engine as _;
use fava::{Fava, PreparedRouter};
use fava_primitives::{Event, RelayUrl};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_transport_mock::MockTransport;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::ServerUrl;

#[derive(Clone, Default)]
pub(crate) struct NoStore;

impl PublicationStore for NoStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

pub(crate) struct FixedRelay(pub RelayUrl);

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

pub(crate) fn test_fava() -> Fava {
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

pub(crate) fn test_fava_with_relay(relay: &RelayUrl) -> (Fava, MockTransport) {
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
pub(crate) struct HttpRequest {
    pub method: String,
    pub target: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    pub fn decode_nostr_auth(&self) -> Option<Event> {
        let header = self.header("authorization")?;
        let encoded = header.strip_prefix("Nostr ")?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}

pub(crate) struct HttpResponse {
    pub status: u16,
    pub reason_phrase: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn new(status: u16, reason_phrase: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            reason_phrase,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub async fn write_to(self, stream: &mut TcpStream) {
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

pub(crate) struct TestHttpServer {
    pub url: ServerUrl,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for TestHttpServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub(crate) async fn spawn_http_server<F, Fut>(handler: F) -> TestHttpServer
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

pub(crate) async fn spawn_raw_server<F, Fut>(handler: F) -> TestHttpServer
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

pub(crate) async fn read_http_head(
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

pub(crate) async fn read_http_request(stream: &mut TcpStream) -> std::io::Result<HttpRequest> {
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

/// Allocates a guaranteed-closed localhost port for testing connection refused errors.
pub(crate) async fn closed_server_url() -> ServerUrl {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    ServerUrl::parse(&format!("http://{addr}")).unwrap()
}
