//! The relay's NIP-11 document: fetched on first observation and again when
//! the relay connects anew.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use fava_live::Live;
use nostr::prelude::PublicKey;

use super::Shared;
use crate::context::{DocumentState, RelayDocument};
use crate::transport::DocumentResult;

impl Shared {
    pub(super) fn document(self: &Arc<Self>) -> Live<DocumentState> {
        if !self.document.requested.swap(true, Ordering::AcqRel) {
            self.fetch_document();
        }
        self.document.value.live()
    }

    pub(super) fn document_connected(self: &Arc<Self>) {
        let earlier = self.document.connections.fetch_add(1, Ordering::AcqRel);
        if earlier > 0 && self.document.requested.load(Ordering::Acquire) {
            self.fetch_document();
        }
    }

    fn fetch_document(self: &Arc<Self>) {
        if self.is_shutdown() {
            return;
        }
        let fetch = self.transport.document(self.url.clone());
        let slot = Arc::clone(&self.document);
        let mut stop = self.stop.subscribe();
        self.tasks.spawn(async move {
            let result = tokio::select! {
                _ = stop.wait_for(|stopped| *stopped) => return,
                result = fetch => result,
            };
            let state = match result {
                Ok(DocumentResult::Present(fields)) => {
                    let self_key = fields
                        .get("self")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|key| PublicKey::parse(key).ok());
                    Ok(RelayDocument { fields, self_key })
                }
                Ok(DocumentResult::Missing) => Err("relay serves no NIP-11 document".to_owned()),
                Err(_) if matches!(slot.value.snapshot().as_ref(), Some(Ok(_))) => return,
                Err(error) => Err(error.to_string()),
            };
            let _ = slot.value.set(Some(state));
        });
    }
}
