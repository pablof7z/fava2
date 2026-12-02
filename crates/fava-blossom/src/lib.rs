//! Blossom media support: kind 10063 server lists, kind 24242 auth, and streaming blob HTTP
//! operations.
#![doc = include_str!("../README.md")]

mod auth;
mod body;
mod delete;
mod download;
mod error;
mod list;
mod server_list;
mod types;
#[cfg(feature = "uniffi")]
mod uniffi;
mod upload;

#[cfg(test)]
mod tests;

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

use std::sync::OnceLock;

use fava::{Fava, Filter, LatestQuery};
use fava_primitives::PublicKey;

pub use auth::{AuthAction, auth_event};
pub use delete::DeleteBuilder;
pub use download::{DownloadBuilder, DownloadChunk, DownloadStream, DownloadTarget};
pub use error::{BlossomError, ServerFailure, ServerFailureKind};
pub use list::ListBuilder;
pub use server_list::ServerList;
pub use tokio_util::sync::CancellationToken;
pub use types::{BlobDescriptor, BlobHash, BlossomUrl, ServerUrl, TransferProgress};
pub use upload::{UploadBuilder, UploadSource};

/// BUD-03 user media server list event kind.
pub const KIND_SERVER_LIST: u16 = 10063;

/// BUD-01/BUD-02 Blossom HTTP authorization event kind.
pub const KIND_AUTH: u16 = 24242;

/// Blossom operations on [`Fava`]: `use fava_blossom::FavaBlossom;`.
pub trait FavaBlossom {
    /// A lazy read of `author`'s newest kind `10063` media server list, `None` until one is known.
    ///
    /// Nothing starts until [`LatestQuery::start`]: chain relay, cache, staleness, or session
    /// options before starting. Subscribes under `self`'s routers; dropping the returned
    /// [`LatestSubscription`](fava::LatestSubscription) keeps the subscription running while any
    /// clone of `.live()` or a view derived from it is held. Requires a Tokio runtime.
    fn blossom_servers(&self, author: PublicKey) -> LatestQuery<ServerList>;

    /// Starts a BUD-02 `PUT /upload` request targeting one Blossom server.
    fn blossom_upload(&self, server: ServerUrl, source: impl Into<UploadSource>) -> UploadBuilder;

    /// Starts a BUD-01/BUD-02 `GET /<sha256>[.<ext>]` download with automatic server fallback and
    /// incremental SHA-256 verification.
    fn blossom_download(&self, target: impl Into<DownloadTarget>) -> DownloadBuilder;

    /// Starts a BUD-02 `GET /list/<pubkey>` request on `server`.
    fn blossom_list(&self, server: ServerUrl, pubkey: PublicKey) -> ListBuilder;

    /// Starts a BUD-02 `DELETE /<sha256>` request on `server`.
    fn blossom_delete(&self, server: ServerUrl, sha256: BlobHash) -> DeleteBuilder;
}

impl FavaBlossom for Fava {
    fn blossom_servers(&self, author: PublicKey) -> LatestQuery<ServerList> {
        self.subscribe(Filter::new().kinds(KIND_SERVER_LIST).authors(author))
            .latest(|event| Some(ServerList::from(event)))
    }

    fn blossom_upload(&self, server: ServerUrl, source: impl Into<UploadSource>) -> UploadBuilder {
        UploadBuilder::new(self.clone(), server, source.into())
    }

    fn blossom_download(&self, target: impl Into<DownloadTarget>) -> DownloadBuilder {
        DownloadBuilder::new(self.clone(), target.into())
    }

    fn blossom_list(&self, server: ServerUrl, pubkey: PublicKey) -> ListBuilder {
        ListBuilder::new(self.clone(), server, pubkey)
    }

    fn blossom_delete(&self, server: ServerUrl, sha256: BlobHash) -> DeleteBuilder {
        DeleteBuilder::new(self.clone(), server, sha256)
    }
}

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

pub(crate) fn http_client() -> &'static reqwest::Client {
    HTTP_CLIENT.get_or_init(reqwest::Client::new)
}
