use std::fmt;
use std::future::Future;
use std::io::Read as _;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body::{Body, Frame, SizeHint};
use tokio::io::{AsyncRead, ReadBuf};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::TransferProgress;
use crate::error::is_cancelled;

/// Streaming chunk size for file hashing, file uploads, and reader uploads (64 KiB).
pub(crate) const CHUNK_SIZE: usize = 64 * 1024;

pub(crate) type ProgressCallback = Arc<dyn Fn(TransferProgress) + Send + Sync>;

#[derive(Clone, Debug)]
pub(crate) enum BodyError {
    Cancelled,
    Io(String),
}

impl fmt::Display for BodyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("upload body cancelled"),
            Self::Io(message) => write!(formatter, "upload body I/O error: {message}"),
        }
    }
}

impl std::error::Error for BodyError {}

#[derive(Clone, Default)]
pub(crate) struct BodyFailureSlot(Arc<Mutex<Option<BodyError>>>);

impl BodyFailureSlot {
    pub(crate) fn record(&self, error: &BodyError) {
        let mut slot = self.0.lock().expect("body failure slot lock poisoned");
        if slot.is_none() {
            *slot = Some(error.clone());
        }
    }

    pub(crate) fn take(&self) -> Option<BodyError> {
        self.0
            .lock()
            .expect("body failure slot lock poisoned")
            .clone()
    }
}

struct BytesState {
    remaining: Bytes,
    transferred: u64,
    total: u64,
}

/// Streams an in-memory [`Bytes`] buffer in 64 KiB chunks with progress and cancellation.
pub(crate) struct BytesBody {
    state: Mutex<BytesState>,
    on_progress: Option<ProgressCallback>,
    cancel: Option<CancellationToken>,
    failure: BodyFailureSlot,
}

impl BytesBody {
    pub(crate) fn new(
        bytes: Bytes,
        on_progress: Option<ProgressCallback>,
        cancel: Option<CancellationToken>,
        failure: BodyFailureSlot,
    ) -> Self {
        let total = bytes.len() as u64;
        Self {
            state: Mutex::new(BytesState {
                remaining: bytes,
                transferred: 0,
                total,
            }),
            on_progress,
            cancel,
            failure,
        }
    }
}

impl Body for BytesBody {
    type Data = Bytes;
    type Error = BodyError;

    fn poll_frame(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        if is_cancelled(self.cancel.as_ref()) {
            let error = BodyError::Cancelled;
            self.failure.record(&error);
            return Poll::Ready(Some(Err(error)));
        }

        let (chunk, progress) = {
            let mut state = self.state.lock().expect("bytes body lock poisoned");
            if state.remaining.is_empty() {
                return Poll::Ready(None);
            }
            let len = state.remaining.len().min(CHUNK_SIZE);
            let chunk = state.remaining.split_to(len);
            state.transferred += chunk.len() as u64;
            let progress = TransferProgress {
                transferred: state.transferred,
                total: Some(state.total),
            };
            (chunk, progress)
        };

        if let Some(callback) = &self.on_progress {
            callback(progress);
        }

        Poll::Ready(Some(Ok(Frame::data(chunk))))
    }

    fn is_end_stream(&self) -> bool {
        self.state
            .lock()
            .expect("bytes body lock poisoned")
            .remaining
            .is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        let remaining = self
            .state
            .lock()
            .expect("bytes body lock poisoned")
            .remaining
            .len() as u64;
        SizeHint::with_exact(remaining)
    }
}

enum FilePhase {
    Idle(Option<std::fs::File>),
    Reading(JoinHandle<std::io::Result<(std::fs::File, Bytes)>>),
    Done,
}

struct FileState {
    phase: FilePhase,
    transferred: u64,
    total: u64,
}

/// Streams a [`std::fs::File`] in 64 KiB chunks via `spawn_blocking` with progress and
/// cancellation.
pub(crate) struct FileBody {
    state: Mutex<FileState>,
    on_progress: Option<ProgressCallback>,
    cancel: Option<CancellationToken>,
    failure: BodyFailureSlot,
}

impl FileBody {
    pub(crate) fn new(
        file: std::fs::File,
        total: u64,
        on_progress: Option<ProgressCallback>,
        cancel: Option<CancellationToken>,
        failure: BodyFailureSlot,
    ) -> Self {
        let phase = if total == 0 {
            FilePhase::Done
        } else {
            FilePhase::Idle(Some(file))
        };
        Self {
            state: Mutex::new(FileState {
                phase,
                transferred: 0,
                total,
            }),
            on_progress,
            cancel,
            failure,
        }
    }
}

impl Body for FileBody {
    type Data = Bytes;
    type Error = BodyError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        if is_cancelled(self.cancel.as_ref()) {
            let mut state = self.state.lock().expect("file body lock poisoned");
            state.phase = FilePhase::Done;
            let error = BodyError::Cancelled;
            self.failure.record(&error);
            return Poll::Ready(Some(Err(error)));
        }

        let outcome = {
            let mut state = self.state.lock().expect("file body lock poisoned");
            loop {
                let remaining = state.total.saturating_sub(state.transferred);
                match &mut state.phase {
                    FilePhase::Done => return Poll::Ready(None),
                    FilePhase::Idle(file_slot) => {
                        if remaining == 0 {
                            state.phase = FilePhase::Done;
                            return Poll::Ready(None);
                        }
                        let Some(mut file) = file_slot.take() else {
                            state.phase = FilePhase::Done;
                            return Poll::Ready(None);
                        };
                        let to_read = remaining.min(CHUNK_SIZE as u64) as usize;
                        let handle = tokio::task::spawn_blocking(move || {
                            let mut buf = vec![0u8; to_read];
                            let read = file.read(&mut buf)?;
                            buf.truncate(read);
                            Ok((file, Bytes::from(buf)))
                        });
                        state.phase = FilePhase::Reading(handle);
                    }
                    FilePhase::Reading(handle) => match Pin::new(handle).poll(cx) {
                        Poll::Pending => return Poll::Pending,
                        Poll::Ready(Ok(Ok((file, chunk)))) => {
                            if is_cancelled(self.cancel.as_ref()) {
                                state.phase = FilePhase::Done;
                                let error = BodyError::Cancelled;
                                self.failure.record(&error);
                                return Poll::Ready(Some(Err(error)));
                            }
                            if chunk.is_empty() {
                                state.phase = FilePhase::Done;
                                if state.transferred < state.total {
                                    let error = BodyError::Io(
                                        "unexpected EOF while streaming file upload".to_owned(),
                                    );
                                    self.failure.record(&error);
                                    return Poll::Ready(Some(Err(error)));
                                }
                                return Poll::Ready(None);
                            }
                            state.transferred += chunk.len() as u64;
                            if state.transferred >= state.total {
                                state.phase = FilePhase::Done;
                            } else {
                                state.phase = FilePhase::Idle(Some(file));
                            }
                            let progress = TransferProgress {
                                transferred: state.transferred,
                                total: Some(state.total),
                            };
                            break (chunk, progress);
                        }
                        Poll::Ready(Ok(Err(io_error))) => {
                            state.phase = FilePhase::Done;
                            let error = BodyError::Io(io_error.to_string());
                            self.failure.record(&error);
                            return Poll::Ready(Some(Err(error)));
                        }
                        Poll::Ready(Err(join_error)) => {
                            state.phase = FilePhase::Done;
                            let error = BodyError::Io(join_error.to_string());
                            self.failure.record(&error);
                            return Poll::Ready(Some(Err(error)));
                        }
                    },
                }
            }
        };

        let (chunk, progress) = outcome;
        if let Some(callback) = &self.on_progress {
            callback(progress);
        }
        Poll::Ready(Some(Ok(Frame::data(chunk))))
    }

    fn is_end_stream(&self) -> bool {
        matches!(
            self.state.lock().expect("file body lock poisoned").phase,
            FilePhase::Done
        )
    }

    fn size_hint(&self) -> SizeHint {
        let state = self.state.lock().expect("file body lock poisoned");
        SizeHint::with_exact(state.total.saturating_sub(state.transferred))
    }
}

struct ReaderState {
    reader: Box<dyn AsyncRead + Unpin + Send + Sync>,
    buf: Vec<u8>,
    transferred: u64,
    total: u64,
    done: bool,
}

/// Streams a pre-hashed [`AsyncRead`] in 64 KiB chunks with progress and cancellation.
pub(crate) struct ReaderBody {
    state: Mutex<ReaderState>,
    on_progress: Option<ProgressCallback>,
    cancel: Option<CancellationToken>,
    failure: BodyFailureSlot,
}

impl ReaderBody {
    pub(crate) fn new(
        reader: Box<dyn AsyncRead + Unpin + Send + Sync>,
        total: u64,
        on_progress: Option<ProgressCallback>,
        cancel: Option<CancellationToken>,
        failure: BodyFailureSlot,
    ) -> Self {
        Self {
            state: Mutex::new(ReaderState {
                reader,
                buf: vec![0u8; CHUNK_SIZE],
                transferred: 0,
                total,
                done: total == 0,
            }),
            on_progress,
            cancel,
            failure,
        }
    }
}

impl Body for ReaderBody {
    type Data = Bytes;
    type Error = BodyError;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        if is_cancelled(self.cancel.as_ref()) {
            let mut state = self.state.lock().expect("reader body lock poisoned");
            state.done = true;
            let error = BodyError::Cancelled;
            self.failure.record(&error);
            return Poll::Ready(Some(Err(error)));
        }

        let (chunk, progress) = {
            let mut state = self.state.lock().expect("reader body lock poisoned");
            if state.done {
                return Poll::Ready(None);
            }
            let remaining = state.total.saturating_sub(state.transferred);
            if remaining == 0 {
                state.done = true;
                return Poll::Ready(None);
            }
            let max_len = remaining.min(CHUNK_SIZE as u64) as usize;
            let ReaderState {
                reader,
                buf,
                transferred,
                total,
                done,
            } = &mut *state;
            let mut read_buf = ReadBuf::new(&mut buf[..max_len]);
            match Pin::new(&mut **reader).poll_read(cx, &mut read_buf) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Ok(())) => {
                    let filled = read_buf.filled();
                    if filled.is_empty() {
                        *done = true;
                        if *transferred < *total {
                            let error = BodyError::Io(
                                "unexpected EOF while streaming reader upload".to_owned(),
                            );
                            self.failure.record(&error);
                            return Poll::Ready(Some(Err(error)));
                        }
                        return Poll::Ready(None);
                    }
                    let chunk = Bytes::copy_from_slice(filled);
                    *transferred += chunk.len() as u64;
                    if *transferred >= *total {
                        *done = true;
                    }
                    let progress = TransferProgress {
                        transferred: *transferred,
                        total: Some(*total),
                    };
                    (chunk, progress)
                }
                Poll::Ready(Err(io_error)) => {
                    *done = true;
                    let error = BodyError::Io(io_error.to_string());
                    self.failure.record(&error);
                    return Poll::Ready(Some(Err(error)));
                }
            }
        };

        if let Some(callback) = &self.on_progress {
            callback(progress);
        }

        Poll::Ready(Some(Ok(Frame::data(chunk))))
    }

    fn is_end_stream(&self) -> bool {
        self.state.lock().expect("reader body lock poisoned").done
    }

    fn size_hint(&self) -> SizeHint {
        let state = self.state.lock().expect("reader body lock poisoned");
        SizeHint::with_exact(state.total.saturating_sub(state.transferred))
    }
}
