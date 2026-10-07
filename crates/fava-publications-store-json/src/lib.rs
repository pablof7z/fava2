//! Per-publication JSON persistence for `fava-publications`.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;

use fava_publications::{
    PublicationError, PublicationId, PublicationProgress, PublicationRecord, PublicationStore,
    StoreFailure,
};
use fava_relay::Sent;
use nostr::prelude::{Event, RelayUrl};
use serde::{Deserialize, Serialize};

/// A JSON file per unfinished publication under an app-provided directory.
#[derive(Clone, Debug)]
pub struct JsonPublicationStore {
    directory: PathBuf,
}

impl JsonPublicationStore {
    /// Creates an adapter. The directory is first touched by `load` or `save`.
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    fn path(&self, id: PublicationId) -> PathBuf {
        self.directory.join(format!("{id}.json"))
    }
}

impl PublicationStore for JsonPublicationStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(file_failure(error)),
        };
        let mut records = Vec::new();
        for entry in entries {
            let entry = entry.map_err(file_failure)?;
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let wire: WirePublication =
                serde_json::from_slice(&fs::read(&path).map_err(file_failure)?).map_err(codec)?;
            records.push(wire.into_record()?);
        }
        Ok(records)
    }

    fn save(&self, publication: PublicationRecord) -> Result<(), StoreFailure> {
        let path = self.path(publication.id);
        if publication.is_terminal() {
            return match fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(file_failure(error)),
            };
        }
        fs::create_dir_all(&self.directory).map_err(file_failure)?;
        let bytes =
            serde_json::to_vec(&WirePublication::from_record(publication)).map_err(codec)?;
        let mut temporary = OsString::from(path.as_os_str());
        temporary.push(".tmp");
        let write = || -> io::Result<()> {
            let mut file = File::create(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&temporary, &path)
        };
        write().map_err(file_failure)
    }
}

fn file_failure(error: io::Error) -> StoreFailure {
    StoreFailure::new(format!("publication JSON store: {error}"))
}

fn codec(error: serde_json::Error) -> StoreFailure {
    StoreFailure::new(format!("publication JSON codec: {error}"))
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

impl WirePublication {
    fn from_record(record: PublicationRecord) -> Self {
        let progress = match record.progress {
            PublicationProgress::Signing => WireProgress::Signing,
            PublicationProgress::Accepting => WireProgress::Accepting,
            PublicationProgress::Accepted => WireProgress::Accepted,
            PublicationProgress::Failed(PublicationError::Signing(message)) => {
                WireProgress::SigningFailed(message)
            }
            PublicationProgress::Failed(PublicationError::Event(message)) => {
                WireProgress::EventFailed(message)
            }
        };
        Self {
            id: record.id.to_string(),
            routing: record.routing,
            stopped: record.stopped,
            event: record.event,
            progress,
            destinations: record
                .destinations
                .into_iter()
                .map(|relay| relay.to_string())
                .collect(),
            answers: record
                .answers
                .into_iter()
                .map(|(relay, answer)| WireAnswer {
                    relay: relay.to_string(),
                    answer: match answer {
                        Sent::Accepted { message } => WireSent::Accepted(message),
                        Sent::Refused { message } => WireSent::Refused(message),
                    },
                })
                .collect(),
        }
    }

    fn into_record(self) -> Result<PublicationRecord, StoreFailure> {
        let id = self
            .id
            .parse()
            .map_err(|error| StoreFailure::new(format!("invalid publication id: {error}")))?;
        let progress = match self.progress {
            WireProgress::Signing => PublicationProgress::Signing,
            WireProgress::Accepting => PublicationProgress::Accepting,
            WireProgress::Accepted => PublicationProgress::Accepted,
            WireProgress::SigningFailed(message) => {
                PublicationProgress::Failed(PublicationError::Signing(message))
            }
            WireProgress::EventFailed(message) => {
                PublicationProgress::Failed(PublicationError::Event(message))
            }
        };
        let destinations = self
            .destinations
            .into_iter()
            .map(|relay| {
                RelayUrl::parse(&relay)
                    .map_err(|_| StoreFailure::new("invalid persisted destination relay"))
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        let answers = self
            .answers
            .into_iter()
            .map(|answer| {
                let relay = RelayUrl::parse(&answer.relay)
                    .map_err(|_| StoreFailure::new("invalid persisted answer relay"))?;
                let answer = match answer.answer {
                    WireSent::Accepted(message) => Sent::Accepted { message },
                    WireSent::Refused(message) => Sent::Refused { message },
                };
                Ok((relay, answer))
            })
            .collect::<Result<BTreeMap<_, _>, StoreFailure>>()?;
        Ok(PublicationRecord {
            id,
            routing: self.routing,
            stopped: self.stopped,
            event: self.event,
            progress,
            destinations,
            answers,
        })
    }
}
