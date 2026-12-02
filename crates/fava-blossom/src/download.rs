use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use bytes::Bytes;
use fava::{Fava, Session};
use fava_primitives::PublicKey;
use fava_signer::SignError;
use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::auth::{AuthAction, sign_auth_header};
use crate::body::ProgressCallback;
use crate::error::{cancellable, extract_reason, is_cancelled};
use crate::server_list::resolve_author_servers;
use crate::{
    BlobHash, BlossomError, BlossomUrl, ServerFailure, ServerFailureKind, ServerUrl,
    TransferProgress, http_client,
};

const MAX_PREALLOC_BYTES: usize = 1024 * 1024;

/// Target for a Blossom blob download: either a bare SHA-256 digest or a parsed [`BlossomUrl`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
pub enum DownloadTarget {
    /// Download by SHA-256 hash using `.servers(...)` and/or `.author(...)`.
    Hash(BlobHash),
    /// Download from a parsed Blossom URL (its server is tried first and its extension preserved).
    Url(BlossomUrl),
}

impl From<BlobHash> for DownloadTarget {
    fn from(hash: BlobHash) -> Self {
        Self::Hash(hash)
    }
}

impl From<BlossomUrl> for DownloadTarget {
    fn from(url: BlossomUrl) -> Self {
        Self::Url(url)
    }
}

/// Items yielded by [`DownloadStream::next`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadChunk {
    /// Next slice of response bytes as it arrives from the active server.
    Data(Bytes),
    /// The previous server failed mid-stream or failed SHA-256 verification and the stream has
    /// switched to `server`; consumers must discard previously received bytes and restart at 0.
    Reset { server: ServerUrl },
}

/// Builder for a BUD-01/BUD-02 `GET /<sha256>[.<ext>]` download with automatic server fallback,
/// chunked streaming, and incremental SHA-256 verification.
#[must_use = "a download does nothing until `.stream()` or `.bytes()`"]
pub struct DownloadBuilder {
    fava: Fava,
    sha256: BlobHash,
    url_server: Option<ServerUrl>,
    extension: Option<String>,
    explicit_servers: Vec<ServerUrl>,
    author: Option<PublicKey>,
    session: Option<Session>,
    on_progress: Option<ProgressCallback>,
    cancel: Option<CancellationToken>,
}

impl DownloadBuilder {
    pub(crate) fn new(fava: Fava, target: DownloadTarget) -> Self {
        let (sha256, url_server, extension) = match target {
            DownloadTarget::Hash(hash) => (hash, None, None),
            DownloadTarget::Url(url) => (
                url.sha256(),
                Some(url.server().clone()),
                url.extension().map(ToOwned::to_owned),
            ),
        };
        Self {
            fava,
            sha256,
            url_server,
            extension,
            explicit_servers: Vec::new(),
            author: None,
            session: None,
            on_progress: None,
            cancel: None,
        }
    }

    /// Adds explicit fallback servers in caller order (deduplicated by [`ServerUrl`] equality).
    pub fn servers(mut self, servers: impl IntoIterator<Item = ServerUrl>) -> Self {
        self.explicit_servers.extend(servers);
        self
    }

    /// Sets an author whose kind `10063` media server list will be resolved lazily if earlier
    /// candidate servers fail or none were supplied.
    pub fn author(mut self, author: PublicKey) -> Self {
        self.author = Some(author);
        self
    }

    /// Sets or overrides the optional `.<ext>` path suffix requested from servers.
    pub fn extension(mut self, extension: impl Into<String>) -> Self {
        let ext = extension.into();
        let cleaned = ext.trim_start_matches('.').to_owned();
        self.extension = (!cleaned.is_empty()).then_some(cleaned);
        self
    }

    /// Uses `session` instead of `fava`'s logged-in session when retrying `401`/`403` responses
    /// with kind `24242` `get` authorization. A read-only session is only rejected if a server
    /// requires authorization.
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.session = Some(session.into());
        self
    }

    /// Invoked synchronously as bytes arrive (and reset to `transferred = 0` on fallback reset).
    pub fn on_progress(
        mut self,
        callback: impl Fn(TransferProgress) + Send + Sync + 'static,
    ) -> Self {
        self.on_progress = Some(Arc::new(callback));
        self
    }

    /// Cancels server discovery, requests, auth retries, and chunk streaming when triggered.
    pub fn cancel_token(mut self, token: CancellationToken) -> Self {
        self.cancel = Some(token);
        self
    }

    /// Opens the first reachable candidate server and returns a verified [`DownloadStream`].
    pub async fn stream(self) -> Result<DownloadStream, BlossomError> {
        let mut queue = VecDeque::new();
        let mut seen = HashSet::new();

        if let Some(server) = self.url_server
            && seen.insert(server.clone())
        {
            queue.push_back(server);
        }
        for server in self.explicit_servers {
            if seen.insert(server.clone()) {
                queue.push_back(server);
            }
        }

        let mut planner = FallbackPlanner {
            fava: self.fava,
            sha256: self.sha256,
            extension: self.extension,
            session: self.session,
            cancel: self.cancel.clone(),
            queue,
            seen,
            author: self.author,
            author_resolved: false,
            failures: Vec::new(),
        };

        let active = match planner.open_next().await? {
            Some(active) => active,
            None => {
                return if planner.failures.is_empty() {
                    Err(BlossomError::NoServers)
                } else {
                    Err(BlossomError::AllServersFailed(planner.failures))
                };
            }
        };

        Ok(DownloadStream {
            planner,
            active,
            hasher: Sha256::new(),
            transferred: 0,
            yielded_any_chunk: false,
            on_progress: self.on_progress,
            finished: false,
        })
    }

    /// Downloads, verifies SHA-256, and returns the complete blob bytes (retrying on fallback).
    pub async fn bytes(self) -> Result<Bytes, BlossomError> {
        self.stream().await?.collect().await
    }
}

struct ActiveResponse {
    server: ServerUrl,
    response: reqwest::Response,
    content_type: Option<String>,
    content_length: Option<u64>,
}

struct FallbackPlanner {
    fava: Fava,
    sha256: BlobHash,
    extension: Option<String>,
    session: Option<Session>,
    cancel: Option<CancellationToken>,
    queue: VecDeque<ServerUrl>,
    seen: HashSet<ServerUrl>,
    author: Option<PublicKey>,
    author_resolved: bool,
    failures: Vec<ServerFailure>,
}

impl FallbackPlanner {
    async fn next_candidate(&mut self) -> Result<Option<ServerUrl>, BlossomError> {
        if is_cancelled(self.cancel.as_ref()) {
            return Err(BlossomError::Cancelled);
        }
        if let Some(server) = self.queue.pop_front() {
            return Ok(Some(server));
        }
        if !self.author_resolved
            && let Some(author) = self.author
        {
            self.author_resolved = true;
            let discovered =
                resolve_author_servers(&self.fava, author, self.cancel.as_ref()).await?;
            for server in discovered {
                if self.seen.insert(server.clone()) {
                    self.queue.push_back(server);
                }
            }
            return Ok(self.queue.pop_front());
        }
        Ok(None)
    }

    async fn open_next(&mut self) -> Result<Option<ActiveResponse>, BlossomError> {
        while let Some(server) = self.next_candidate().await? {
            match self.try_open_server(&server).await? {
                Ok(active) => return Ok(Some(active)),
                Err(kind) => self.failures.push(ServerFailure { server, kind }),
            }
        }
        Ok(None)
    }

    async fn try_open_server(
        &self,
        server: &ServerUrl,
    ) -> Result<Result<ActiveResponse, ServerFailureKind>, BlossomError> {
        let cancel_ref = self.cancel.as_ref();
        if is_cancelled(cancel_ref) {
            return Err(BlossomError::Cancelled);
        }

        let url = server.blob_url(self.sha256, self.extension.as_deref());
        let response = match cancellable(cancel_ref, http_client().get(&url).send()).await? {
            Ok(response) => response,
            Err(error) => {
                if is_cancelled(cancel_ref) {
                    return Err(BlossomError::Cancelled);
                }
                return Ok(Err(ServerFailureKind::Transport(error.to_string())));
            }
        };

        let status = response.status();
        let response = if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            let initial_reason = extract_reason(response.headers());
            match sign_auth_header(
                &self.fava,
                self.session.as_ref(),
                AuthAction::Get(self.sha256),
                cancel_ref,
            )
            .await
            {
                Ok(auth_header) => {
                    let retry = cancellable(
                        cancel_ref,
                        http_client()
                            .get(&url)
                            .header(AUTHORIZATION, auth_header)
                            .send(),
                    )
                    .await?;
                    match retry {
                        Ok(retry_response) => retry_response,
                        Err(error) => {
                            if is_cancelled(cancel_ref) {
                                return Err(BlossomError::Cancelled);
                            }
                            return Ok(Err(ServerFailureKind::Transport(error.to_string())));
                        }
                    }
                }
                Err(BlossomError::Cancelled) => return Err(BlossomError::Cancelled),
                Err(BlossomError::Sign(SignError::NoSigner)) => {
                    return Ok(Err(ServerFailureKind::Http {
                        status: status.as_u16(),
                        reason: initial_reason,
                    }));
                }
                Err(BlossomError::Sign(sign_error)) => {
                    return Ok(Err(ServerFailureKind::Sign(sign_error)));
                }
                Err(other) => return Err(other),
            }
        } else {
            response
        };

        let final_status = response.status();
        if !final_status.is_success() {
            let reason = extract_reason(response.headers());
            return Ok(Err(ServerFailureKind::Http {
                status: final_status.as_u16(),
                reason,
            }));
        }

        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned);
        let content_length = response.content_length();

        Ok(Ok(ActiveResponse {
            server: server.clone(),
            response,
            content_type,
            content_length,
        }))
    }
}

/// Verified streaming download with automatic mid-stream and hash-mismatch server fallback.
pub struct DownloadStream {
    planner: FallbackPlanner,
    active: ActiveResponse,
    hasher: Sha256,
    transferred: u64,
    yielded_any_chunk: bool,
    on_progress: Option<ProgressCallback>,
    finished: bool,
}

impl DownloadStream {
    /// Expected SHA-256 digest being verified.
    pub const fn sha256(&self) -> BlobHash {
        self.planner.sha256
    }

    /// The Blossom server currently streaming data.
    pub fn server(&self) -> &ServerUrl {
        &self.active.server
    }

    /// The active server's `Content-Type` header, when present.
    pub fn content_type(&self) -> Option<&str> {
        self.active.content_type.as_deref()
    }

    /// The active server's `Content-Length`, when known.
    pub const fn content_length(&self) -> Option<u64> {
        self.active.content_length
    }

    /// Yields the next verified chunk, a [`DownloadChunk::Reset`] when falling back to another
    /// server after partial bytes were yielded, or `None` once the full blob's SHA-256 matches.
    pub async fn next(&mut self) -> Option<Result<DownloadChunk, BlossomError>> {
        if self.finished {
            return None;
        }
        if is_cancelled(self.planner.cancel.as_ref()) {
            self.finished = true;
            return Some(Err(BlossomError::Cancelled));
        }

        loop {
            let chunk_result =
                match cancellable(self.planner.cancel.as_ref(), self.active.response.chunk()).await
                {
                    Ok(result) => result,
                    Err(cancelled) => {
                        self.finished = true;
                        return Some(Err(cancelled));
                    }
                };

            match chunk_result {
                Ok(Some(chunk)) => {
                    if chunk.is_empty() {
                        continue;
                    }
                    self.hasher.update(&chunk);
                    self.transferred += chunk.len() as u64;
                    self.yielded_any_chunk = true;
                    if let Some(callback) = &self.on_progress {
                        callback(TransferProgress {
                            transferred: self.transferred,
                            total: self.active.content_length,
                        });
                    }
                    return Some(Ok(DownloadChunk::Data(chunk)));
                }
                Ok(None) => {
                    let digest = std::mem::take(&mut self.hasher).finalize();
                    let actual = BlobHash::from_byte_array(digest.into());
                    if actual == self.planner.sha256 {
                        self.finished = true;
                        return None;
                    }
                    self.planner.failures.push(ServerFailure {
                        server: self.active.server.clone(),
                        kind: ServerFailureKind::HashMismatch {
                            expected: self.planner.sha256,
                            actual,
                        },
                    });
                }
                Err(error) => {
                    if is_cancelled(self.planner.cancel.as_ref()) {
                        self.finished = true;
                        return Some(Err(BlossomError::Cancelled));
                    }
                    self.planner.failures.push(ServerFailure {
                        server: self.active.server.clone(),
                        kind: ServerFailureKind::Transport(error.to_string()),
                    });
                }
            }

            // Current server failed mid-stream or on SHA-256 verification; try remaining servers.
            match self.planner.open_next().await {
                Ok(Some(next_active)) => {
                    self.active = next_active;
                    self.hasher = Sha256::new();
                    self.transferred = 0;
                    if self.yielded_any_chunk {
                        self.yielded_any_chunk = false;
                        if let Some(callback) = &self.on_progress {
                            callback(TransferProgress {
                                transferred: 0,
                                total: self.active.content_length,
                            });
                        }
                        return Some(Ok(DownloadChunk::Reset {
                            server: self.active.server.clone(),
                        }));
                    }
                }
                Ok(None) => {
                    self.finished = true;
                    let failures = std::mem::take(&mut self.planner.failures);
                    return Some(Err(BlossomError::AllServersFailed(failures)));
                }
                Err(error) => {
                    self.finished = true;
                    return Some(Err(error));
                }
            }
        }
    }

    /// Consumes the stream, discarding partial bytes on [`DownloadChunk::Reset`], and returns the
    /// SHA-256-verified blob bytes.
    pub async fn collect(mut self) -> Result<Bytes, BlossomError> {
        let initial_cap = self
            .active
            .content_length
            .and_then(|len| usize::try_from(len).ok())
            .map_or(0, |len| len.min(MAX_PREALLOC_BYTES));
        let mut buf = Vec::with_capacity(initial_cap);
        while let Some(item) = self.next().await {
            match item? {
                DownloadChunk::Data(chunk) => buf.extend_from_slice(&chunk),
                DownloadChunk::Reset { .. } => buf.clear(),
            }
        }
        Ok(Bytes::from(buf))
    }
}
