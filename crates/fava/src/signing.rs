use std::sync::Arc;

use fava_event_builder::EventBuilder;
use fava_live::{Live, Value};
use fava_primitives::Event;
use fava_signer::SignError;
use tokio::task::JoinHandle;

use crate::Fava;

/// The result of signing a draft without publishing it.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]
pub enum SigningStatus {
    Pending,
    Signed { event: Arc<Event> },
    Failed { error: Arc<SignError> },
}

/// An in-flight signing request. Dropping it abandons any pending signer response.
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct Signing {
    status: Live<SigningStatus>,
    task: JoinHandle<()>,
}

impl Signing {
    pub fn status(&self) -> Live<SigningStatus> {
        self.status.clone()
    }
}

impl Drop for Signing {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Fava {
    /// Starts signing with the session captured by `sign`, without waiting for the signer.
    pub fn start_signing(&self, draft: impl Into<EventBuilder>) -> Signing {
        let pending = self.sign(draft);
        let value = Value::new(SigningStatus::Pending);
        let status = value.live();
        let task = tokio::spawn(async move {
            let status = match pending.await {
                Ok(event) => SigningStatus::Signed {
                    event: Arc::new(event),
                },
                Err(error) => SigningStatus::Failed {
                    error: Arc::new(error),
                },
            };
            let _ = value.set(status);
        });
        Signing { status, task }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use fava_primitives::{PublicKey, Signature};
    use fava_signer::{Signer, SignerFuture};
    use fava_test_support::TestAccount;
    use tokio::sync::oneshot;

    use super::*;

    #[tokio::test]
    async fn dropping_signing_releases_a_pending_signer() {
        struct PendingSigner {
            key: PublicKey,
            started: Mutex<Option<oneshot::Sender<()>>>,
            abandoned: Mutex<Option<oneshot::Sender<()>>>,
        }
        impl Signer for PendingSigner {
            fn public_key(&self) -> PublicKey {
                self.key
            }

            fn signature(&self, _: &Event) -> SignerFuture<Signature> {
                let abandoned = self.abandoned.lock().unwrap().take().unwrap();
                let started = self.started.lock().unwrap().take().unwrap();
                Box::pin(async move {
                    let _until_drop = abandoned;
                    let _ = started.send(());
                    std::future::pending().await
                })
            }
        }

        let (start_tx, started) = oneshot::channel();
        let (abandon_tx, abandoned) = oneshot::channel();
        let fava = crate::tests::quiet_fava();
        let signer: Arc<dyn Signer> = Arc::new(PendingSigner {
            key: TestAccount::new("pending").public_key(),
            started: Mutex::new(Some(start_tx)),
            abandoned: Mutex::new(Some(abandon_tx)),
        });
        fava.log_in(signer);
        let request = fava.start_signing(EventBuilder::new().kind(1));
        tokio::time::timeout(Duration::from_secs(3), started)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(
            *request.status().snapshot(),
            SigningStatus::Pending
        ));
        drop(request);
        assert!(
            tokio::time::timeout(Duration::from_secs(3), abandoned)
                .await
                .unwrap()
                .is_err()
        );
    }
}
