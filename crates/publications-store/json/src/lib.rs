//! JSON persistence for durable fava-publications intents.
#![doc = include_str!("../README.md")]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use fava_publications::{PublicationId, PublicationRecord, PublicationStore, StoreFailure};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "uniffi")]
mod uniffi;

/// Stores each publication at `<directory>/<publication-id>.json`.
#[derive(Clone, Debug)]
pub struct JsonPublicationStore {
    directory: PathBuf,
}

impl JsonPublicationStore {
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
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(StoreFailure::new(error.to_string())),
        };
        let records = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .filter_map(|path| {
                let bytes = fs::read(path).ok()?;
                serde_json::from_slice(&bytes).ok()
            })
            .collect();
        Ok(records)
    }

    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
        if publication.is_terminal() {
            return match fs::remove_file(self.path(publication.id)) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(StoreFailure::new(error.to_string())),
            };
        }
        fs::create_dir_all(&self.directory)
            .map_err(|error| StoreFailure::new(error.to_string()))?;
        let bytes = serde_json::to_vec(publication)
            .map_err(|error| StoreFailure::new(error.to_string()))?;
        let target = self.path(publication.id);
        let temp = self.directory.join(format!(
            "{}.json.{}.{}.tmp",
            publication.id,
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        if let Err(error) = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, &target)) {
            let _ = fs::remove_file(&temp);
            return Err(StoreFailure::new(error.to_string()));
        }
        Ok(())
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use fava_event_builder::EventBuilder;
    use fava_event_model::EventCallback;
    use fava_primitives::{Event, KIND_TEXT_NOTE, RelayUrl};
    use fava_publications::FavaPublications;
    use fava_scope::Scope;
    use fava_test_support::TestAccount;

    use super::JsonPublicationStore;

    fn discarded() -> EventCallback {
        Arc::new(|_| {})
    }

    /// Alice's scope, which signs the unsigned events these tests only store.
    fn alices_scope() -> Scope {
        Scope::default().with_session(TestAccount::new("alice").signer())
    }

    /// An event nobody has signed yet; these tests only store it.
    fn unsigned(content: &str) -> Event {
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content(content)
            .finalize(TestAccount::new("alice").public_key())
            .unwrap()
    }

    #[tokio::test]
    async fn reloads_the_full_record_and_connection_session() {
        let directory =
            std::env::temp_dir().join(format!("fava-publications-json-{}", std::process::id()));
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let alice = TestAccount::new("alice");
        let scope = Scope::default()
            .with_session(alice.signer())
            .with_on_relays([relay.clone()]);
        let event = alice.note("offline", 7).await;
        let publications = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        publications.on_event(discarded());
        let id = publications.publish(Arc::new(event), scope).unwrap();
        drop(publications);

        let reopened = FavaPublications::open(JsonPublicationStore::new(&directory)).unwrap();
        reopened.on_event(discarded());
        let publication = reopened.publication(id).unwrap().snapshot().record.clone();
        assert_eq!(publication.session, Some(alice.public_key()));
        assert_eq!(publication.targets, BTreeSet::from([relay]));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_terminal_record_removes_its_file_and_an_unfinished_one_reloads() {
        use fava_publications::PublicationStore;

        let directory = std::env::temp_dir().join(format!(
            "fava-publications-json-terminal-{}",
            std::process::id()
        ));
        let store = JsonPublicationStore::new(&directory);
        // Input only: records built by `fava-publications`; the store is what is asserted.
        let input_directory = directory.with_extension("input");
        let publications =
            FavaPublications::open(JsonPublicationStore::new(&input_directory)).unwrap();
        let record_of = |id| {
            publications
                .publication(id)
                .unwrap()
                .snapshot()
                .record
                .clone()
        };
        let unfinished = publications
            .publish(Arc::new(unsigned("waiting")), alices_scope())
            .unwrap();
        let stopped = publications
            .publish(Arc::new(unsigned("stopped")), alices_scope())
            .unwrap();
        publications.stop(stopped);
        let (unfinished, terminal) = (record_of(unfinished), record_of(stopped));

        store.save(&unfinished).unwrap();
        assert!(store.path(unfinished.id).exists());
        assert_eq!(store.load().unwrap(), vec![unfinished.clone()]);

        let mut was_unfinished = terminal.clone();
        was_unfinished.stopped = false;
        store.save(&was_unfinished).unwrap();
        assert!(store.path(terminal.id).exists());
        store.save(&terminal).unwrap();
        assert!(!store.path(terminal.id).exists());
        assert_eq!(store.load().unwrap(), vec![unfinished]);

        std::fs::remove_dir_all(directory).unwrap();
        std::fs::remove_dir_all(input_directory).unwrap();
    }

    #[tokio::test]
    async fn gave_up_terminal_record_deletes_json_file_and_does_not_reload() {
        use fava_publications::{PublicationStore, RelayAnswer};

        let directory = std::env::temp_dir().join(format!(
            "fava-publications-json-gave-up-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let store = JsonPublicationStore::new(&directory);
        let alice = TestAccount::new("alice");
        let accepted = RelayUrl::parse("wss://accepted.example").unwrap();
        let dead = RelayUrl::parse("wss://dead.example").unwrap();
        let event = Arc::new(alice.note("give up json", 1).await);
        let publications = FavaPublications::open(store.clone()).unwrap();
        let id = publications
            .publish(
                event,
                Scope::default().with_exclusive_relays([accepted.clone(), dead.clone()]),
            )
            .unwrap();
        publications.answer(
            id,
            accepted,
            RelayAnswer::Accepted {
                message: "ok".into(),
            },
        );
        let mut record = publications
            .publication(id)
            .unwrap()
            .snapshot()
            .record
            .clone();
        assert!(!record.is_terminal());
        assert!(store.path(id).exists());

        record.gave_up.insert(dead);
        assert!(record.is_terminal());
        store.save(&record).unwrap();
        assert!(!store.path(id).exists());
        assert!(store.load().unwrap().is_empty());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn load_ignores_stray_tmp_files_and_skips_corrupt_json_files() {
        use fava_publications::PublicationStore;

        let directory = std::env::temp_dir().join(format!(
            "fava-publications-json-corrupt-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        let store = JsonPublicationStore::new(&directory);
        let publications = FavaPublications::open(store.clone()).unwrap();
        let id = publications
            .publish(Arc::new(unsigned("valid")), alices_scope())
            .unwrap();
        let valid = publications
            .publication(id)
            .unwrap()
            .snapshot()
            .record
            .clone();

        std::fs::write(
            directory.join(format!("{id}.json.99999.0.tmp")),
            b"{\"truncated\":",
        )
        .unwrap();
        std::fs::write(directory.join("corrupt.json"), b"{\"id\": \"truncated").unwrap();

        let loaded = store.load().unwrap();
        assert_eq!(loaded, vec![valid]);

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn sigkill_mid_save_preserves_pre_kill_committed_records() {
        use fava_publications::PublicationStore;
        use std::time::{Duration, Instant};

        const CHILD_DIR_ENV: &str = "FAVA_JSON_STORE_SIGKILL_CHILD_DIR";
        const READY_FILE_ENV: &str = "FAVA_JSON_STORE_SIGKILL_READY_FILE";

        if let (Ok(dir), Ok(ready_file)) = (
            std::env::var(CHILD_DIR_ENV),
            std::env::var(READY_FILE_ENV),
        ) {
            let store = JsonPublicationStore::new(&dir);
            let publications = FavaPublications::open(store.clone()).unwrap();
            let first = publications
                .publish(Arc::new(unsigned("committed-first")), alices_scope())
                .unwrap();
            let second = publications
                .publish(Arc::new(unsigned("committed-second")), alices_scope())
                .unwrap();
            let churn = publications
                .publish(Arc::new(unsigned("churning")), alices_scope())
                .unwrap();
            let mut churn_record = publications
                .publication(churn)
                .unwrap()
                .snapshot()
                .record
                .clone();

            let ready_tmp = format!("{ready_file}.tmp");
            std::fs::write(&ready_tmp, format!("{first}\n{second}\n")).unwrap();
            std::fs::rename(&ready_tmp, &ready_file).unwrap();

            let deadline = Instant::now() + Duration::from_secs(30);
            let mut counter: u64 = 0;
            while Instant::now() < deadline {
                let relay = RelayUrl::parse(&format!("wss://churn-{}.example", counter % 64))
                    .unwrap();
                churn_record.targets.clear();
                churn_record.targets.insert(relay);
                let _ = store.save(&churn_record);
                counter = counter.wrapping_add(1);
            }
            return;
        }

        let base = std::env::temp_dir().join(format!(
            "fava-publications-json-sigkill-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let store_dir = base.join("store");
        let ready_file = base.join("ready");
        std::fs::create_dir_all(&base).unwrap();

        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("tests::sigkill_mid_save_preserves_pre_kill_committed_records")
            .env(CHILD_DIR_ENV, &store_dir)
            .env(READY_FILE_ENV, &ready_file)
            .spawn()
            .expect("spawn sigkill child");

        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready_file.exists() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for sigkill child to commit baseline records"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let ids_text = std::fs::read_to_string(&ready_file).unwrap();
        let committed_ids: BTreeSet<String> = ids_text
            .lines()
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        assert_eq!(committed_ids.len(), 2);

        // Let the child actively churn atomic saves before hard kill (SIGKILL on Unix).
        std::thread::sleep(Duration::from_millis(25));
        child.kill().expect("send SIGKILL to child");
        let _ = child.wait();

        let store = JsonPublicationStore::new(&store_dir);
        let loaded = store.load().expect("reopen after SIGKILL must succeed");
        let loaded_ids: BTreeSet<String> = loaded
            .iter()
            .map(|record| record.id.to_string())
            .collect();
        for id in &committed_ids {
            assert!(
                loaded_ids.contains(id),
                "committed publication {id} missing after SIGKILL; loaded={loaded_ids:?}"
            );
        }

        let reopened = FavaPublications::open(store).expect("FavaPublications::open after SIGKILL");
        let reopened_ids: BTreeSet<String> = reopened
            .publications()
            .into_iter()
            .map(|live| live.snapshot().record.id.to_string())
            .collect();
        for id in &committed_ids {
            assert!(reopened_ids.contains(id));
        }

        std::fs::remove_dir_all(base).unwrap();
    }
}
