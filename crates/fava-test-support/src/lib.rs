use std::sync::Arc;

use fava_accounts::FavaAccounts;
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, Kind, PublicKey, Timestamp};
use fava_signer_local::LocalSigner;

/// Deterministic account with a local signer: the same name always yields the same key (name up
/// to 31 bytes). It signs through `FavaAccounts::sign`, the one way events are signed.
pub struct TestAccount {
    accounts: FavaAccounts,
    signer: Arc<LocalSigner>,
    public_key: PublicKey,
}

impl TestAccount {
    pub fn new(name: &str) -> Self {
        let mut private_key = [0u8; 32];
        private_key[0] = 1;
        private_key[1..=name.len()].copy_from_slice(name.as_bytes());
        let signer = Arc::new(LocalSigner::from_private_key_bytes(private_key).unwrap());
        let accounts = FavaAccounts::new();
        let public_key = accounts.add_signer(signer.clone());
        Self {
            accounts,
            signer,
            public_key,
        }
    }

    pub fn public_key(&self) -> PublicKey {
        self.public_key
    }

    /// The signer, for a test that attaches this account to a `Fava`.
    pub fn signer(&self) -> Arc<LocalSigner> {
        Arc::clone(&self.signer)
    }

    /// Signs `event`, which this account must have authored.
    pub async fn sign(&self, event: Event) -> Event {
        self.accounts
            .sign(Some(self.public_key), event)
            .await
            .unwrap()
    }

    /// Signed kind-1 event at a fixed time.
    pub async fn note(&self, content: &str, created_at: u64) -> Event {
        self.sign(
            EventBuilder::new()
                .kind(Kind::TEXT_NOTE)
                .content(content)
                .created_at(Timestamp::from_secs(created_at))
                .finalize(self.public_key)
                .unwrap(),
        )
        .await
    }
}
