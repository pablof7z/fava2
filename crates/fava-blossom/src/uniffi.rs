//! The Swift projection of this crate, compiled with the `uniffi` feature.
//!
//! All `packageBlossom*` functions are `package`-visible (`uniffi.toml`), and
//! `swift/FavaBlossom.swift` is the one public door on `Fava`. Every async call takes a
//! [`TransferCancel`] whose [`CancellationToken`] Swift trips from `withTaskCancellationHandler`
//! and `AsyncThrowingStream` cancellation (`docs/specs/swift-bindings.md` A6).

use std::sync::Arc;

use fava::Fava;
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, ParseError, PublicKey, Timestamp};
use fava_signer::{AnySigner, Signer};
use tokio::sync::Mutex;

use crate::{
    BlobDescriptor, BlobHash, BlossomError, BlossomUrl, CancellationToken, DownloadChunk,
    DownloadStream, DownloadTarget, FavaBlossom, ServerList, ServerUrl, TransferProgress,
    UploadSource,
};

fava_uniffi::by_value!(ServerUrl, BlobHash, BlossomUrl);

fava_uniffi::live!(
    /// An author's newest kind 10063 Blossom server list, live: `nil` until one is known.
    LiveServerList, Option<ServerList>
);

/// A chunk yielded by a streaming Blossom download.
#[derive(uniffi::Enum)]
#[uniffi(name = "BlossomDownloadChunk")]
enum UniffiDownloadChunk {
    /// Next slice of response bytes as it arrives from the active server.
    Data(Vec<u8>),
    /// The previous server failed mid-stream or failed SHA-256 verification and the stream switched
    /// to `server`; consumers must discard previously received bytes and restart at 0.
    Reset { server: ServerUrl },
}

/// Receives synchronous byte-progress callbacks during streaming uploads and downloads.
#[uniffi::export(with_foreign)]
trait ProgressListener: Send + Sync {
    fn on_progress(&self, progress: TransferProgress);
}

/// Cancels an in-flight Blossom HTTP operation from Swift (`swift-bindings` A6).
#[derive(uniffi::Object)]
struct TransferCancel {
    token: CancellationToken,
}

#[fava_uniffi::export]
impl TransferCancel {
    #[uniffi::constructor(name = "new")]
    fn uniffi_new() -> Arc<Self> {
        Arc::new(Self {
            token: CancellationToken::new(),
        })
    }

    #[uniffi::method(name = "cancel")]
    fn uniffi_cancel(&self) {
        self.token.cancel();
    }
}

/// Pull-based handle over a verified streaming Blossom download.
#[derive(uniffi::Object)]
struct BlossomDownloadStream {
    sha256: BlobHash,
    inner: Mutex<DownloadStream>,
}

#[fava_uniffi::export]
impl BlossomDownloadStream {
    #[uniffi::method(name = "sha256")]
    fn uniffi_sha256(&self) -> BlobHash {
        self.sha256
    }

    #[uniffi::method(name = "server")]
    async fn uniffi_server(&self) -> ServerUrl {
        self.inner.lock().await.server().clone()
    }

    #[uniffi::method(name = "contentType")]
    async fn uniffi_content_type(&self) -> Option<String> {
        self.inner
            .lock()
            .await
            .content_type()
            .map(ToOwned::to_owned)
    }

    #[uniffi::method(name = "contentLength")]
    async fn uniffi_content_length(&self) -> Option<u64> {
        self.inner.lock().await.content_length()
    }

    /// Pulls the next verified chunk, a reset notice on mid-stream fallback, or `nil` at verified
    /// EOF.
    #[uniffi::method(name = "nextChunk")]
    async fn uniffi_next_chunk(&self) -> Result<Option<UniffiDownloadChunk>, BlossomError> {
        let mut stream = self.inner.lock().await;
        match stream.next().await {
            Some(Ok(DownloadChunk::Data(bytes))) => {
                Ok(Some(UniffiDownloadChunk::Data(bytes.to_vec())))
            }
            Some(Ok(DownloadChunk::Reset { server })) => {
                Ok(Some(UniffiDownloadChunk::Reset { server }))
            }
            Some(Err(error)) => Err(error),
            None => Ok(None),
        }
    }
}

#[fava_uniffi::export]
impl ServerUrl {
    #[uniffi::constructor(name = "parse")]
    fn uniffi_parse(text: String) -> Result<Self, Arc<ParseError>> {
        Self::parse(&text).map_err(Arc::new)
    }

    #[uniffi::method(name = "asStr")]
    fn uniffi_as_str(&self) -> String {
        self.as_str().to_owned()
    }
}

#[fava_uniffi::export]
impl BlobHash {
    #[uniffi::constructor(name = "fromHex")]
    fn uniffi_from_hex(text: String) -> Result<Self, Arc<ParseError>> {
        Self::from_hex(&text).map_err(Arc::new)
    }

    #[uniffi::constructor(name = "sha256")]
    fn uniffi_sha256(bytes: Vec<u8>) -> Self {
        Self::sha256(&bytes)
    }

    #[uniffi::method(name = "toHex")]
    fn uniffi_to_hex(&self) -> String {
        self.to_hex()
    }

    #[uniffi::method(name = "toBytes")]
    fn uniffi_to_bytes(&self) -> Vec<u8> {
        self.to_bytes().to_vec()
    }
}

#[fava_uniffi::export]
impl BlossomUrl {
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(server: ServerUrl, sha256: BlobHash, extension: Option<String>) -> Self {
        Self::new(server, sha256, extension)
    }

    #[uniffi::constructor(name = "parse")]
    fn uniffi_parse(text: String) -> Result<Self, Arc<ParseError>> {
        Self::parse(&text).map_err(Arc::new)
    }

    #[uniffi::method(name = "server")]
    fn uniffi_server(&self) -> ServerUrl {
        self.server().clone()
    }

    #[uniffi::method(name = "sha256")]
    fn uniffi_sha256(&self) -> BlobHash {
        self.sha256()
    }

    #[uniffi::method(name = "extension")]
    fn uniffi_extension(&self) -> Option<String> {
        self.extension().map(ToOwned::to_owned)
    }

    #[uniffi::method(name = "asStr")]
    fn uniffi_as_str(&self) -> String {
        self.as_str().to_owned()
    }
}

#[fava_uniffi::export]
impl ServerList {
    #[uniffi::constructor(name = "new")]
    fn uniffi_new() -> Arc<Self> {
        Arc::new(Self::new())
    }

    #[uniffi::constructor(name = "fromEvent")]
    fn uniffi_from_event(event: &Arc<Event>) -> Arc<Self> {
        Arc::new(Self::from(event.as_ref()))
    }

    #[uniffi::method(name = "servers")]
    fn uniffi_servers(&self) -> Vec<ServerUrl> {
        self.servers()
    }

    #[uniffi::method(name = "addServer")]
    fn uniffi_add_server(&self, url: ServerUrl) -> Arc<Self> {
        Arc::new(self.clone().add_server(&url))
    }

    #[uniffi::method(name = "removeServer")]
    fn uniffi_remove_server(&self, url: ServerUrl) -> Arc<Self> {
        Arc::new(self.clone().remove_server(&url))
    }

    /// Converts this server list into an [`EventBuilder`] for `fava.publish(.builder(...)).start()`.
    #[uniffi::method(name = "toEventBuilder")]
    fn uniffi_to_event_builder(&self) -> Arc<EventBuilder> {
        Arc::new(EventBuilder::from(self.clone()))
    }
}

/// The newest kind 10063 server list of `author` as a live value (`FavaBlossom::blossom_servers`).
#[fava_uniffi::export(name = "packageBlossomServers")]
fn uniffi_blossom_servers(fava: &Arc<Fava>, author: PublicKey) -> Arc<LiveServerList> {
    LiveServerList::new(fava.blossom_servers(author).start().live())
}

#[fava_uniffi::export(name = "packageBlossomUploadBytes")]
async fn uniffi_blossom_upload_bytes(
    fava: Arc<Fava>,
    server: ServerUrl,
    bytes: Vec<u8>,
    content_type: Option<String>,
    signer: Option<Arc<dyn AnySigner>>,
    on_progress: Option<Arc<dyn ProgressListener>>,
    cancel: Arc<TransferCancel>,
) -> Result<BlobDescriptor, BlossomError> {
    let mut builder = fava
        .blossom_upload(server, UploadSource::bytes(bytes))
        .cancel_token(cancel.token.clone());
    if let Some(content_type) = content_type {
        builder = builder.content_type(content_type);
    }
    if let Some(signer) = signer {
        let signer: Arc<dyn Signer> = signer;
        builder = builder.with_session(signer);
    }
    if let Some(listener) = on_progress {
        builder = builder.on_progress(move |progress| listener.on_progress(progress));
    }
    builder.send().await
}

#[fava_uniffi::export(name = "packageBlossomUploadFile")]
async fn uniffi_blossom_upload_file(
    fava: Arc<Fava>,
    server: ServerUrl,
    path: String,
    content_type: Option<String>,
    signer: Option<Arc<dyn AnySigner>>,
    on_progress: Option<Arc<dyn ProgressListener>>,
    cancel: Arc<TransferCancel>,
) -> Result<BlobDescriptor, BlossomError> {
    let mut builder = fava
        .blossom_upload(server, UploadSource::file(path))
        .cancel_token(cancel.token.clone());
    if let Some(content_type) = content_type {
        builder = builder.content_type(content_type);
    }
    if let Some(signer) = signer {
        let signer: Arc<dyn Signer> = signer;
        builder = builder.with_session(signer);
    }
    if let Some(listener) = on_progress {
        builder = builder.on_progress(move |progress| listener.on_progress(progress));
    }
    builder.send().await
}

#[allow(clippy::too_many_arguments)]
fn build_download(
    fava: &Fava,
    target: DownloadTarget,
    servers: Vec<ServerUrl>,
    author: Option<PublicKey>,
    extension: Option<String>,
    signer: Option<Arc<dyn AnySigner>>,
    on_progress: Option<Arc<dyn ProgressListener>>,
    cancel: &TransferCancel,
) -> crate::DownloadBuilder {
    let mut builder = fava
        .blossom_download(target)
        .servers(servers)
        .cancel_token(cancel.token.clone());
    if let Some(author) = author {
        builder = builder.author(author);
    }
    if let Some(extension) = extension {
        builder = builder.extension(extension);
    }
    if let Some(signer) = signer {
        let signer: Arc<dyn Signer> = signer;
        builder = builder.with_session(signer);
    }
    if let Some(listener) = on_progress {
        builder = builder.on_progress(move |progress| listener.on_progress(progress));
    }
    builder
}

#[allow(clippy::too_many_arguments)]
#[fava_uniffi::export(name = "packageBlossomDownloadStream")]
async fn uniffi_blossom_download_stream(
    fava: Arc<Fava>,
    target: DownloadTarget,
    servers: Vec<ServerUrl>,
    author: Option<PublicKey>,
    extension: Option<String>,
    signer: Option<Arc<dyn AnySigner>>,
    on_progress: Option<Arc<dyn ProgressListener>>,
    cancel: Arc<TransferCancel>,
) -> Result<Arc<BlossomDownloadStream>, BlossomError> {
    let stream = build_download(
        &fava,
        target,
        servers,
        author,
        extension,
        signer,
        on_progress,
        &cancel,
    )
    .stream()
    .await?;
    let sha256 = stream.sha256();
    Ok(Arc::new(BlossomDownloadStream {
        sha256,
        inner: Mutex::new(stream),
    }))
}

#[allow(clippy::too_many_arguments)]
#[fava_uniffi::export(name = "packageBlossomDownloadBytes")]
async fn uniffi_blossom_download_bytes(
    fava: Arc<Fava>,
    target: DownloadTarget,
    servers: Vec<ServerUrl>,
    author: Option<PublicKey>,
    extension: Option<String>,
    signer: Option<Arc<dyn AnySigner>>,
    on_progress: Option<Arc<dyn ProgressListener>>,
    cancel: Arc<TransferCancel>,
) -> Result<Vec<u8>, BlossomError> {
    let bytes = build_download(
        &fava,
        target,
        servers,
        author,
        extension,
        signer,
        on_progress,
        &cancel,
    )
    .bytes()
    .await?;
    Ok(bytes.to_vec())
}

#[fava_uniffi::export(name = "packageBlossomList")]
async fn uniffi_blossom_list(
    fava: Arc<Fava>,
    server: ServerUrl,
    pubkey: PublicKey,
    since: Option<Timestamp>,
    until: Option<Timestamp>,
    signer: Option<Arc<dyn AnySigner>>,
    cancel: Arc<TransferCancel>,
) -> Result<Vec<BlobDescriptor>, BlossomError> {
    let mut builder = fava
        .blossom_list(server, pubkey)
        .cancel_token(cancel.token.clone());
    if let Some(since) = since {
        builder = builder.since(since);
    }
    if let Some(until) = until {
        builder = builder.until(until);
    }
    if let Some(signer) = signer {
        let signer: Arc<dyn Signer> = signer;
        builder = builder.with_session(signer);
    }
    builder.send().await
}

#[fava_uniffi::export(name = "packageBlossomDelete")]
async fn uniffi_blossom_delete(
    fava: Arc<Fava>,
    server: ServerUrl,
    sha256: BlobHash,
    signer: Option<Arc<dyn AnySigner>>,
    cancel: Arc<TransferCancel>,
) -> Result<(), BlossomError> {
    let mut builder = fava
        .blossom_delete(server, sha256)
        .cancel_token(cancel.token.clone());
    if let Some(signer) = signer {
        let signer: Arc<dyn Signer> = signer;
        builder = builder.with_session(signer);
    }
    builder.send().await
}

#[cfg(test)]
mod tests;
