use base64::Engine as _;
use fava::{Fava, Session};
use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{Tag, Timestamp};
use fava_signer::{SignError, Signer};
use tokio_util::sync::CancellationToken;

use crate::error::cancellable;
use crate::{BlobHash, BlossomError, KIND_AUTH};

/// Default BUD-01/BUD-02 authorization event expiration window (5 minutes).
pub(crate) const DEFAULT_AUTH_EXPIRATION_SECS: u64 = 300;

/// The Blossom action authorized by a kind `24242` event (BUD-01/BUD-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthAction {
    /// `t = "upload"`, `x = <sha256>`.
    Upload(BlobHash),
    /// `t = "get"`, `x = <sha256>`.
    Get(BlobHash),
    /// `t = "list"`.
    List,
    /// `t = "delete"`, `x = <sha256>`.
    Delete(BlobHash),
}

/// Constructs an unsigned kind `24242` Blossom authorization draft with `t`, `expiration`,
/// optional `x`, and a short human-readable `content` description.
pub fn auth_event(action: AuthAction, expiration: Timestamp) -> EventBuilder {
    let (verb, content, hash) = match action {
        AuthAction::Upload(hash) => ("upload", "Upload Blob", Some(hash)),
        AuthAction::Get(hash) => ("get", "Get Blob", Some(hash)),
        AuthAction::List => ("list", "List Blobs", None),
        AuthAction::Delete(hash) => ("delete", "Delete Blob", Some(hash)),
    };

    let mut builder = EventBuilder::new()
        .kind(KIND_AUTH)
        .set_content(content)
        .tag(Tag::custom("t", [verb]))
        .tag(Tag::custom(
            "expiration",
            [expiration.as_secs().to_string()],
        ));

    if let Some(hash) = hash {
        builder = builder.tag(Tag::custom("x", [hash.to_hex()]));
    }

    builder
}

pub(crate) async fn sign_auth_header(
    fava: &Fava,
    session: Option<&Session>,
    action: AuthAction,
    cancel: Option<&CancellationToken>,
) -> Result<String, BlossomError> {
    let expiration = Timestamp::from_secs(
        Timestamp::now()
            .as_secs()
            .saturating_add(DEFAULT_AUTH_EXPIRATION_SECS),
    );
    let draft = auth_event(action, expiration);

    let signed = match session {
        Some(session) => {
            let signer = session.signer().ok_or(SignError::NoSigner)?;
            cancellable(cancel, signer.sign(draft)).await??
        }
        None => cancellable(cancel, fava.sign(draft)).await??,
    };

    let json = serde_json::to_vec(&signed)
        .expect("serializing a signed Nostr event as JSON does not fail");
    let encoded = base64::engine::general_purpose::STANDARD.encode(json);
    Ok(format!("Nostr {encoded}"))
}
