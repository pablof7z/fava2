//! The unpublished-queue storage boundary: the store trait, a volatile
//! fixture, a plain-file store, and the JSON codec that app-provided stores
//! use to persist a complete owner state.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fava_relay::Sent;
use nostr::prelude::{Event, RelayUrl};
use serde::{Deserialize, Serialize};

use crate::{Progress, PublicationError, PublicationId, PublicationState, PublicationsSnapshot};

/// An opaque failure reported by the publication persistence boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFailure(String);

impl StoreFailure {
    /// Wraps a persistence diagnostic as a store failure.
    ///
    /// # Arguments
    ///
    /// * `message` - The durable store's diagnostic text.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreFailure {}

/// The storage boundary.  `next` is a complete replacement made by
/// Publications; stores do not interpret publication transitions.
///
/// Publications serializes calls to this synchronous boundary with its native
/// transition lock. Implementations must not synchronously reenter the same
/// Publications owner or invoke its observers from `read` or `commit`.
pub trait UnpublishedQueueStore: Send + Sync + 'static {
    /// Reads the complete persisted publication owner state.
    fn read(&self) -> Result<PublicationStoreState, StoreFailure>;
    /// Persists the complete next owner state. A failure loses that write:
    /// admission returns it to the caller, later transitions ignore it.
    ///
    /// # Arguments
    ///
    /// * `next` - The opaque full state chosen by Publications.
    fn commit(&self, next: PublicationStoreState) -> Result<(), StoreFailure>;
}

/// The complete opaque value read from and committed to an UnpublishedQueueStore.
#[derive(Debug, Clone, Default)]
pub struct PublicationStoreState {
    pub(crate) revision: u64,
    pub(crate) publications: BTreeMap<PublicationId, PublicationState>,
}

impl PublicationStoreState {
    pub(crate) fn snapshot(&self) -> PublicationsSnapshot {
        PublicationsSnapshot {
            revision: self.revision,
            publications: Arc::new(self.publications.clone()),
        }
    }
}

/// Volatile fixture-only UnpublishedQueueStore.
#[derive(Clone, Default)]
pub struct MemoryUnpublishedQueue {
    state: Arc<Mutex<PublicationStoreState>>,
}

impl MemoryUnpublishedQueue {
    /// Creates an empty volatile store suitable for tests and examples.
    ///
    /// # Examples
    ///
    /// ```
    /// use fava_publications::MemoryUnpublishedQueue;
    ///
    /// let _store = MemoryUnpublishedQueue::new();
    /// ```
    pub fn new() -> Self {
        Self::default()
    }
}

impl UnpublishedQueueStore for MemoryUnpublishedQueue {
    /// Returns the volatile complete state.
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        Ok(self
            .state
            .lock()
            .expect("memory publication store poisoned")
            .clone())
    }

    /// Replaces the volatile state.
    fn commit(&self, next: PublicationStoreState) -> Result<(), StoreFailure> {
        *self
            .state
            .lock()
            .expect("memory publication store poisoned") = next;
        Ok(())
    }
}

/// Durable UnpublishedQueueStore keeping the whole state in one JSON file.
///
/// A commit writes the encoded state to the file name with `.tmp` appended,
/// syncs it, and renames it over the file. A missing file reads as an empty
/// state; any other read or decode failure is a [`StoreFailure`].
///
/// # Examples
///
/// ```
/// use fava_publications::FileUnpublishedQueue;
///
/// let _store = FileUnpublishedQueue::new("publications.json");
/// ```
#[derive(Clone)]
pub struct FileUnpublishedQueue {
    path: PathBuf,
}

impl FileUnpublishedQueue {
    /// Creates a store over `path`. The file is not touched until a read or commit.
    ///
    /// # Arguments
    ///
    /// * `path` - The JSON file holding the complete state.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl UnpublishedQueueStore for FileUnpublishedQueue {
    /// Reads and decodes the file; a missing file is the empty state.
    fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
        match fs::read(&self.path) {
            Ok(bytes) => decode_store_state(&bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Ok(PublicationStoreState::default())
            }
            Err(error) => Err(file_failure(error)),
        }
    }

    /// Replaces the file with the encoded state through a synced temporary file.
    fn commit(&self, next: PublicationStoreState) -> Result<(), StoreFailure> {
        let bytes = encode_store_state(&next)?;
        let mut temporary = OsString::from(self.path.as_os_str());
        temporary.push(".tmp");
        let write = || -> io::Result<()> {
            let mut file = File::create(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&temporary, &self.path)
        };
        write().map_err(file_failure)
    }
}

fn file_failure(error: io::Error) -> StoreFailure {
    StoreFailure::new(format!("publication file store: {error}"))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireState {
    revision: u64,
    publications: Vec<WirePublication>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WirePublication {
    id: String,
    routing: bool,
    stopped: bool,
    event: Event,
    progress: WireProgress,
    destinations: Vec<String>,
    answers: Vec<WireAnswer>,
}
#[derive(Serialize, Deserialize)]
enum WireProgress {
    Signing,
    Accepting,
    Accepted,
    SigningFailed(String),
    EventFailed(String),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireAnswer {
    relay: String,
    answer: WireSent,
}
#[derive(Serialize, Deserialize)]
enum WireSent {
    Accepted(String),
    Refused(String),
}

/// For app-provided stores: serializes a complete owner level.
pub fn encode_store_state(state: &PublicationStoreState) -> Result<Vec<u8>, StoreFailure> {
    let publications = state
        .publications
        .values()
        .map(|publication| {
            let progress = match &publication.progress {
                Progress::Signing => WireProgress::Signing,
                Progress::Accepting => WireProgress::Accepting,
                Progress::Accepted => WireProgress::Accepted,
                Progress::Failed(PublicationError::Signing(message)) => {
                    WireProgress::SigningFailed(message.clone())
                }
                Progress::Failed(PublicationError::Event(message)) => {
                    WireProgress::EventFailed(message.clone())
                }
            };
            Ok(WirePublication {
                id: publication.id.to_string(),
                routing: publication.routing,
                stopped: publication.stopped,
                event: publication.event.clone(),
                progress,
                destinations: publication
                    .destinations
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                answers: publication
                    .answers
                    .iter()
                    .map(|(relay, answer)| WireAnswer {
                        relay: relay.to_string(),
                        answer: match answer {
                            Sent::Accepted { message } => WireSent::Accepted(message.clone()),
                            Sent::Refused { message } => WireSent::Refused(message.clone()),
                        },
                    })
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>, StoreFailure>>()?;
    serde_json::to_vec(&WireState {
        revision: state.revision,
        publications,
    })
    .map_err(codec)
}

/// For app-provided stores: reconstructs only complete durable owner levels.
pub fn decode_store_state(bytes: &[u8]) -> Result<PublicationStoreState, StoreFailure> {
    let wire: WireState = serde_json::from_slice(bytes).map_err(codec)?;
    let mut publications = BTreeMap::new();
    for publication in wire.publications {
        let id = PublicationId::parse(&publication.id)?;
        let event = publication.event;
        let author = event.pubkey;
        let progress = match publication.progress {
            WireProgress::Signing => Progress::Signing,
            WireProgress::Accepting => Progress::Accepting,
            WireProgress::Accepted => Progress::Accepted,
            WireProgress::SigningFailed(message) => {
                Progress::Failed(PublicationError::Signing(message))
            }
            WireProgress::EventFailed(message) => {
                Progress::Failed(PublicationError::Event(message))
            }
        };
        let destinations = publication
            .destinations
            .into_iter()
            .map(|destination| {
                RelayUrl::parse(&destination)
                    .map_err(|_| StoreFailure::new("invalid persisted destination relay"))
            })
            .collect::<Result<BTreeSet<_>, StoreFailure>>()?;
        let answers = publication
            .answers
            .into_iter()
            .map(|answer| {
                let relay = RelayUrl::parse(&answer.relay)
                    .map_err(|_| StoreFailure::new("invalid persisted answer relay"))?;
                Ok((
                    relay,
                    match answer.answer {
                        WireSent::Accepted(message) => Sent::Accepted { message },
                        WireSent::Refused(message) => Sent::Refused { message },
                    },
                ))
            })
            .collect::<Result<BTreeMap<_, _>, StoreFailure>>()?;
        publications.insert(
            id,
            PublicationState {
                id,
                author,
                routing: publication.routing,
                stopped: publication.stopped,
                published: false,
                event,
                progress,
                destinations,
                answers,
            },
        );
    }
    Ok(PublicationStoreState {
        revision: wire.revision,
        publications,
    })
}

fn codec(error: serde_json::Error) -> StoreFailure {
    StoreFailure::new(format!("publication codec failure: {error}"))
}
