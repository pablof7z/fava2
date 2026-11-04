use std::sync::Arc;

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{Event, KIND_TEXT_NOTE, PublicKey, Timestamp};
use fava_signer::Signer;
use fava_signer_local::LocalSigner;

/// Deterministic account with a local signer: the same name always yields the same key (name up
/// to 31 bytes). It signs with its `fava-signer-local` signer.
pub struct TestAccount {
    signer: Arc<LocalSigner>,
    public_key: PublicKey,
}

impl TestAccount {
    pub fn new(name: &str) -> Self {
        let mut private_key = [0u8; 32];
        private_key[0] = 1;
        private_key[1..=name.len()].copy_from_slice(name.as_bytes());
        let signer = Arc::new(LocalSigner::try_from(private_key).unwrap());
        let public_key = signer.public_key();
        Self { signer, public_key }
    }

    pub fn public_key(&self) -> PublicKey {
        self.public_key
    }

    /// The signer, for a test that attaches this account to a `Fava`.
    pub fn signer(&self) -> Arc<LocalSigner> {
        Arc::clone(&self.signer)
    }

    /// Signs `event`, which this account must have authored.
    pub async fn sign(&self, mut event: Event) -> Event {
        event.sig = Some(self.signer.signature(&event).await.unwrap());
        event
    }

    /// Signed kind-1 event at a fixed time.
    pub async fn note(&self, content: &str, created_at: u64) -> Event {
        self.sign(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content(content)
                .created_at(Timestamp::from_secs(created_at))
                .finalize(self.public_key)
                .unwrap(),
        )
        .await
    }
}
