use std::sync::Arc;

use fava::Fava;
use fava_signer::Signer;
use reqwest::header::AUTHORIZATION;
use tokio_util::sync::CancellationToken;

use crate::auth::{AuthAction, sign_auth_header};
use crate::error::{cancellable, extract_reason, is_cancelled};
use crate::{BlobHash, BlossomError, ServerUrl, http_client};

/// Builder for a BUD-02 `DELETE /<sha256>` request.
#[must_use = "a delete request does nothing until `.send()`"]
pub struct DeleteBuilder {
    fava: Fava,
    server: ServerUrl,
    sha256: BlobHash,
    signer: Option<Arc<dyn Signer>>,
    cancel: Option<CancellationToken>,
}

impl DeleteBuilder {
    pub(crate) fn new(fava: Fava, server: ServerUrl, sha256: BlobHash) -> Self {
        Self {
            fava,
            server,
            sha256,
            signer: None,
            cancel: None,
        }
    }

    /// Signs the kind `24242` delete authorization event with `signer` instead of `fava`'s
    /// logged-in session.
    pub fn with_signer(mut self, signer: Arc<dyn Signer>) -> Self {
        self.signer = Some(signer);
        self
    }

    /// Cancels signing and HTTP dispatch when triggered.
    pub fn cancel_token(mut self, token: CancellationToken) -> Self {
        self.cancel = Some(token);
        self
    }

    /// Executes the delete request; succeeds on any `2xx` HTTP status.
    pub async fn send(self) -> Result<(), BlossomError> {
        let cancel_ref = self.cancel.as_ref();
        if is_cancelled(cancel_ref) {
            return Err(BlossomError::Cancelled);
        }

        let auth_header = sign_auth_header(
            &self.fava,
            self.signer.as_ref(),
            AuthAction::Delete(self.sha256),
            cancel_ref,
        )
        .await?;

        let url = self.server.blob_url(self.sha256, None);
        let response = cancellable(
            cancel_ref,
            http_client()
                .delete(&url)
                .header(AUTHORIZATION, auth_header)
                .send(),
        )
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

        let status = response.status();
        if !status.is_success() {
            let reason = extract_reason(response.headers());
            return Err(BlossomError::Server {
                server: self.server,
                status: status.as_u16(),
                reason,
            });
        }

        Ok(())
    }
}
