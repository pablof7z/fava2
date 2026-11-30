use std::sync::Arc;

use fava::Fava;
use fava_primitives::{PublicKey, Timestamp};
use fava_signer::{SignError, Signer};
use reqwest::StatusCode;
use reqwest::header::AUTHORIZATION;
use tokio_util::sync::CancellationToken;

use crate::auth::{AuthAction, sign_auth_header};
use crate::error::{cancellable, extract_reason, is_cancelled};
use crate::{BlobDescriptor, BlossomError, ServerUrl, http_client};

/// Builder for a BUD-02 `GET /list/<pubkey>` request.
#[must_use = "a list request does nothing until `.send()`"]
pub struct ListBuilder {
    fava: Fava,
    server: ServerUrl,
    pubkey: PublicKey,
    since: Option<Timestamp>,
    until: Option<Timestamp>,
    signer: Option<Arc<dyn Signer>>,
    cancel: Option<CancellationToken>,
}

impl ListBuilder {
    pub(crate) fn new(fava: Fava, server: ServerUrl, pubkey: PublicKey) -> Self {
        Self {
            fava,
            server,
            pubkey,
            since: None,
            until: None,
            signer: None,
            cancel: None,
        }
    }

    /// Filters results to blobs uploaded at or after `since`.
    pub fn since(mut self, since: Timestamp) -> Self {
        self.since = Some(since);
        self
    }

    /// Filters results to blobs uploaded at or before `until`.
    pub fn until(mut self, until: Timestamp) -> Self {
        self.until = Some(until);
        self
    }

    /// Uses `signer` instead of `fava`'s logged-in session when retrying `401`/`403` responses
    /// with kind `24242` `list` authorization.
    pub fn with_signer(mut self, signer: Arc<dyn Signer>) -> Self {
        self.signer = Some(signer);
        self
    }

    /// Cancels the request and optional auth retry when triggered.
    pub fn cancel_token(mut self, token: CancellationToken) -> Self {
        self.cancel = Some(token);
        self
    }

    /// Executes the list request and returns the parsed [`BlobDescriptor`] array.
    pub async fn send(self) -> Result<Vec<BlobDescriptor>, BlossomError> {
        let cancel_ref = self.cancel.as_ref();
        if is_cancelled(cancel_ref) {
            return Err(BlossomError::Cancelled);
        }

        let mut url = url::Url::parse(&self.server.list_url(self.pubkey))
            .expect("validated ServerUrl and hex pubkey form a valid URL");
        if self.since.is_some() || self.until.is_some() {
            let mut pairs = url.query_pairs_mut();
            if let Some(since) = self.since {
                pairs.append_pair("since", &since.as_secs().to_string());
            }
            if let Some(until) = self.until {
                pairs.append_pair("until", &until.as_secs().to_string());
            }
        }
        let url_str = url.as_str();

        let response = cancellable(cancel_ref, http_client().get(url_str).send())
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
        let response = if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            let initial_reason = extract_reason(response.headers());
            match sign_auth_header(
                &self.fava,
                self.signer.as_ref(),
                AuthAction::List,
                cancel_ref,
            )
            .await
            {
                Ok(auth_header) => cancellable(
                    cancel_ref,
                    http_client()
                        .get(url_str)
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
                })?,
                Err(BlossomError::Sign(SignError::NoSigner)) => {
                    return Err(BlossomError::Server {
                        server: self.server,
                        status: status.as_u16(),
                        reason: initial_reason,
                    });
                }
                Err(other) => return Err(other),
            }
        } else {
            response
        };

        let final_status = response.status();
        if !final_status.is_success() {
            let reason = extract_reason(response.headers());
            return Err(BlossomError::Server {
                server: self.server,
                status: final_status.as_u16(),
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

        serde_json::from_slice::<Vec<BlobDescriptor>>(&body_bytes).map_err(|error| {
            BlossomError::InvalidResponse {
                server: self.server,
                message: error.to_string(),
            }
        })
    }
}
