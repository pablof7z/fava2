use std::fmt;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;

use bytes::Bytes;
use fava::{Fava, Session};
use reqwest::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE};
use sha2::{Digest, Sha256};
use tokio::io::AsyncRead;
use tokio_util::sync::CancellationToken;

use crate::auth::{AuthAction, sign_auth_header};
use crate::body::{
    BodyError, BodyFailureSlot, BytesBody, CHUNK_SIZE, FileBody, ProgressCallback, ReaderBody,
};
use crate::error::{cancellable, extract_reason, is_cancelled};
use crate::{BlobDescriptor, BlobHash, BlossomError, ServerUrl, TransferProgress, http_client};

/// Input data for a Blossom `PUT /upload` operation.
pub enum UploadSource {
    /// In-memory bytes.
    Bytes(Bytes),
    /// A file on disk, hashed and streamed in 64 KiB chunks without buffering in RAM.
    File(PathBuf),
    /// A pre-hashed asynchronous byte stream with known length.
    Reader {
        reader: Box<dyn AsyncRead + Unpin + Send + Sync>,
        sha256: BlobHash,
        size: u64,
    },
}

impl UploadSource {
    /// Creates an in-memory upload source.
    pub fn bytes(bytes: impl Into<Bytes>) -> Self {
        Self::Bytes(bytes.into())
    }

    /// Creates a streaming file upload source from `path`.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::File(path.into())
    }

    /// Creates a streaming upload source from a pre-hashed [`AsyncRead`].
    pub fn reader(
        reader: impl AsyncRead + Unpin + Send + Sync + 'static,
        sha256: BlobHash,
        size: u64,
    ) -> Self {
        Self::Reader {
            reader: Box::new(reader),
            sha256,
            size,
        }
    }
}

impl From<Bytes> for UploadSource {
    fn from(bytes: Bytes) -> Self {
        Self::Bytes(bytes)
    }
}

impl From<Vec<u8>> for UploadSource {
    fn from(bytes: Vec<u8>) -> Self {
        Self::Bytes(Bytes::from(bytes))
    }
}

impl From<&'static [u8]> for UploadSource {
    fn from(bytes: &'static [u8]) -> Self {
        Self::Bytes(Bytes::from_static(bytes))
    }
}

impl From<PathBuf> for UploadSource {
    fn from(path: PathBuf) -> Self {
        Self::File(path)
    }
}

impl fmt::Debug for UploadSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bytes(bytes) => formatter
                .debug_tuple("UploadSource::Bytes")
                .field(&bytes.len())
                .finish(),
            Self::File(path) => formatter
                .debug_tuple("UploadSource::File")
                .field(path)
                .finish(),
            Self::Reader { sha256, size, .. } => formatter
                .debug_struct("UploadSource::Reader")
                .field("sha256", sha256)
                .field("size", size)
                .finish_non_exhaustive(),
        }
    }
}

/// Builder for a BUD-02 `PUT /upload` request targeting one Blossom server.
#[must_use = "an upload does nothing until `.send()`"]
pub struct UploadBuilder {
    fava: Fava,
    server: ServerUrl,
    source: UploadSource,
    content_type: Option<String>,
    session: Option<Session>,
    on_progress: Option<ProgressCallback>,
    cancel: Option<CancellationToken>,
}

impl UploadBuilder {
    pub(crate) fn new(fava: Fava, server: ServerUrl, source: UploadSource) -> Self {
        Self {
            fava,
            server,
            source,
            content_type: None,
            session: None,
            on_progress: None,
            cancel: None,
        }
    }

    /// Sets the `Content-Type` header sent with the uploaded blob.
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.content_type = Some(content_type.into());
        self
    }

    /// Signs the kind `24242` upload authorization event as `session` instead of `fava`'s
    /// logged-in session. A read-only session fails with `BlossomError::Sign(SignError::NoSigner)`.
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.session = Some(session.into());
        self
    }

    /// Invoked synchronously as each chunk is streamed to the server.
    pub fn on_progress(
        mut self,
        callback: impl Fn(TransferProgress) + Send + Sync + 'static,
    ) -> Self {
        self.on_progress = Some(Arc::new(callback));
        self
    }

    /// Cancels hashing, signing, and streaming when triggered.
    pub fn cancel_token(mut self, token: CancellationToken) -> Self {
        self.cancel = Some(token);
        self
    }

    /// Executes the upload and returns the server's [`BlobDescriptor`].
    pub async fn send(self) -> Result<BlobDescriptor, BlossomError> {
        let cancel_ref = self.cancel.as_ref();
        if is_cancelled(cancel_ref) {
            return Err(BlossomError::Cancelled);
        }

        let failure_slot = BodyFailureSlot::default();
        let (sha256, size, body) = match self.source {
            UploadSource::Bytes(bytes) => {
                let size = bytes.len() as u64;
                let sha256 = BlobHash::sha256(&bytes);
                let body = reqwest::Body::wrap(BytesBody::new(
                    bytes,
                    self.on_progress,
                    self.cancel.clone(),
                    failure_slot.clone(),
                ));
                (sha256, size, body)
            }
            UploadSource::File(path) => {
                let (file, sha256, size) = hash_and_open_file(path, self.cancel.clone()).await?;
                let body = reqwest::Body::wrap(FileBody::new(
                    file,
                    size,
                    self.on_progress,
                    self.cancel.clone(),
                    failure_slot.clone(),
                ));
                (sha256, size, body)
            }
            UploadSource::Reader {
                reader,
                sha256,
                size,
            } => {
                let body = reqwest::Body::wrap(ReaderBody::new(
                    reader,
                    size,
                    self.on_progress,
                    self.cancel.clone(),
                    failure_slot.clone(),
                ));
                (sha256, size, body)
            }
        };

        let auth_header = sign_auth_header(
            &self.fava,
            self.session.as_ref(),
            AuthAction::Upload(sha256),
            cancel_ref,
        )
        .await?;

        let url = self.server.upload_url();
        let mut request = http_client()
            .put(&url)
            .header(AUTHORIZATION, auth_header)
            .header(CONTENT_LENGTH, size)
            .header("x-sha-256", sha256.to_hex());

        if let Some(content_type) = self.content_type {
            request = request.header(CONTENT_TYPE, content_type);
        }

        let response = match cancellable(cancel_ref, request.body(body).send()).await? {
            Ok(response) => response,
            Err(error) => {
                if is_cancelled(cancel_ref) {
                    return Err(BlossomError::Cancelled);
                }
                if let Some(body_error) = failure_slot.take() {
                    return Err(match body_error {
                        BodyError::Cancelled => BlossomError::Cancelled,
                        BodyError::Io(message) => BlossomError::Io(message),
                    });
                }
                return Err(BlossomError::Transport {
                    server: self.server,
                    message: error.to_string(),
                });
            }
        };

        let status = response.status();
        if !status.is_success() {
            let reason = extract_reason(response.headers());
            return Err(BlossomError::Server {
                server: self.server,
                status: status.as_u16(),
                reason,
            });
        }

        let body_bytes = cancellable(cancel_ref, response.bytes())
            .await?
            .map_err(|error| {
                if is_cancelled(cancel_ref) {
                    BlossomError::Cancelled
                } else {
                    BlossomError::Transport {
                        server: self.server.clone(),
                        message: error.to_string(),
                    }
                }
            })?;

        let descriptor =
            serde_json::from_slice::<BlobDescriptor>(&body_bytes).map_err(|error| {
                BlossomError::InvalidResponse {
                    server: self.server.clone(),
                    message: error.to_string(),
                }
            })?;
        if descriptor.sha256 != sha256 {
            return Err(BlossomError::InvalidResponse {
                server: self.server,
                message: format!(
                    "upload descriptor SHA-256 mismatch (expected {sha256}, got {})",
                    descriptor.sha256
                ),
            });
        }
        Ok(descriptor)
    }
}

async fn hash_and_open_file(
    path: PathBuf,
    cancel: Option<CancellationToken>,
) -> Result<(std::fs::File, BlobHash, u64), BlossomError> {
    let cancel_for_blocking = cancel.clone();
    let handle = tokio::task::spawn_blocking(move || {
        let mut file = std::fs::File::open(&path)
            .map_err(|error| BlossomError::Io(format!("{}: {error}", path.display())))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; CHUNK_SIZE];
        let mut total_size = 0u64;

        loop {
            if is_cancelled(cancel_for_blocking.as_ref()) {
                return Err(BlossomError::Cancelled);
            }
            let read = file
                .read(&mut buf)
                .map_err(|error| BlossomError::Io(format!("{}: {error}", path.display())))?;
            if read == 0 {
                break;
            }
            hasher.update(&buf[..read]);
            total_size += read as u64;
        }

        if is_cancelled(cancel_for_blocking.as_ref()) {
            return Err(BlossomError::Cancelled);
        }

        file.seek(SeekFrom::Start(0))
            .map_err(|error| BlossomError::Io(format!("{}: {error}", path.display())))?;

        let sha256 = BlobHash::from_byte_array(hasher.finalize().into());
        Ok((file, sha256, total_size))
    });

    match cancellable(cancel.as_ref(), handle).await? {
        Ok(result) => result,
        Err(join_error) => Err(BlossomError::Io(join_error.to_string())),
    }
}
