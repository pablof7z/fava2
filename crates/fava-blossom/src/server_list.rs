use std::collections::HashSet;
use std::sync::Arc;

use fava::{Backfill, Fava, Filter, ReqState, Subscription};
use fava_event_builder::{Draft, EventBuilder};
use fava_live::Live;
use fava_nip51::List;
use fava_primitives::{Event, PublicKey, Tag};
use tokio_util::sync::CancellationToken;

use crate::error::is_cancelled;
use crate::{BlossomError, KIND_SERVER_LIST, ServerUrl};

/// A BUD-03 kind `10063` media server list built on [`fava_nip51::List`].
///
/// Unrelated tags, malformed `server` tags, and content survive edits unchanged. Publish through
/// `fava.publish(list).start()`.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct ServerList(List);

impl Default for ServerList {
    fn default() -> Self {
        Self::new()
    }
}

impl Draft for ServerList {
    fn draft(&mut self) -> &mut EventBuilder {
        self.0.draft()
    }

    fn draft_ref(&self) -> &EventBuilder {
        self.0.draft_ref()
    }
}

/// Starts editing from an existing event: keeps content and tags, forces kind `10063`, and leaves
/// author, `created_at`, id, and signature unset.
impl From<&Event> for ServerList {
    fn from(event: &Event) -> Self {
        Self(List::from(event).kind(KIND_SERVER_LIST))
    }
}

impl From<Event> for ServerList {
    fn from(event: Event) -> Self {
        Self::from(&event)
    }
}

impl From<ServerList> for EventBuilder {
    fn from(list: ServerList) -> Self {
        Self::from(list.0)
    }
}

impl ServerList {
    /// An empty kind `10063` server list.
    pub fn new() -> Self {
        Self(List::new().kind(KIND_SERVER_LIST))
    }

    /// Valid `["server", url, ...]` tags in order, skipping malformed URLs and deduplicating by
    /// [`ServerUrl`] equality (first occurrence wins).
    pub fn servers(&self) -> Vec<ServerUrl> {
        let mut servers = Vec::new();
        let mut seen = HashSet::new();
        for tag in self.0.draft_ref().tags() {
            if let Some(url) = server_tag_url(tag)
                && seen.insert(url.clone())
            {
                servers.push(url);
            }
        }
        servers
    }

    /// Appends `["server", url]` unless an equivalent [`ServerUrl`] is already present.
    pub fn add_server(self, url: &ServerUrl) -> Self {
        let already_present = self
            .0
            .draft_ref()
            .tags()
            .iter()
            .any(|tag| server_tag_url(tag).as_ref() == Some(url));
        if already_present {
            return self;
        }
        Self(self.0.add_item(Tag::custom("server", [url.as_str()])))
    }

    /// Removes every `server` tag whose value parses to an equal [`ServerUrl`].
    pub fn remove_server(self, url: &ServerUrl) -> Self {
        let matching: Vec<Tag> = self
            .0
            .draft_ref()
            .tags()
            .iter()
            .filter(|tag| server_tag_url(tag).as_ref() == Some(url))
            .cloned()
            .collect();
        let mut list = self.0;
        for tag in matching {
            list = list.remove_item(tag);
        }
        Self(list)
    }
}

fn server_tag_url(tag: &Tag) -> Option<ServerUrl> {
    let row = tag.as_slice();
    (row.first().map(String::as_str) == Some("server"))
        .then(|| row.get(1))
        .flatten()
        .and_then(|value| ServerUrl::parse(value).ok())
}

pub(crate) fn subscribe_server_list(
    fava: &Fava,
    author: PublicKey,
    finite: bool,
) -> (Live<Option<ServerList>>, Subscription) {
    let newest = fava_live::Value::new(None::<Arc<Event>>);
    let read = fava
        .subscribe(Filter::new().kinds(KIND_SERVER_LIST).authors(author))
        .on_change({
            let newest = newest.clone();
            move |change| {
                let mut best = (*newest.snapshot()).clone();
                for id in change.removed {
                    if best.as_ref().is_some_and(|event| event.id == id) {
                        best = None;
                    }
                }
                for event in change.added_or_updated {
                    let newer = best.as_ref().is_none_or(|held| {
                        (event.created_at, event.id) > (held.created_at, held.id)
                    });
                    if newer {
                        best = Some(event);
                    }
                }
                let _ = newest.set(best);
            }
        });
    let subscription = if finite { read.close_on_eose() } else { read }.start();
    let list = newest
        .live()
        .map(|event| event.as_deref().map(ServerList::from));
    (list, subscription)
}

/// Resolves an author's kind `10063` servers lazily: reads `fava.query` from cache first, and only
/// starts a finite `close_on_eose` subscription when no kind `10063` event is cached.
pub(crate) async fn resolve_author_servers(
    fava: &Fava,
    author: PublicKey,
    cancel: Option<&CancellationToken>,
) -> Result<Vec<ServerUrl>, BlossomError> {
    if is_cancelled(cancel) {
        return Err(BlossomError::Cancelled);
    }

    let cached = fava
        .query(Filter::new().kinds(KIND_SERVER_LIST).authors(author))
        .get();
    if let Some(best) = cached
        .into_iter()
        .max_by_key(|event| (event.created_at, event.id))
    {
        return Ok(ServerList::from(&*best).servers());
    }

    let (live_list, subscription) = subscribe_server_list(fava, author, true);
    let failed_requests = subscription
        .requests()
        .map(|requests| {
            requests
                .iter()
                .map(|request| {
                    request
                        .progress
                        .zip(&request.relay.connect_error())
                        .map(|(progress, error)| {
                            matches!(&progress.state, ReqState::Closed(_))
                                || error.as_ref().is_some()
                        })
                })
                .collect::<Vec<_>>()
        })
        .all();

    let state = subscription
        .backfill()
        .zip(&failed_requests)
        .zip(&live_list);
    let mut changes = state.changes();

    loop {
        if is_cancelled(cancel) {
            return Err(BlossomError::Cancelled);
        }
        {
            let snapshot = state.snapshot();
            let ((backfill, failures), list) = (&*snapshot.0, &*snapshot.1);
            if let Some(list) = list {
                return Ok(list.servers());
            }
            match **backfill {
                Backfill::NoRelays | Backfill::Complete => return Ok(Vec::new()),
                Backfill::Pending => {}
            }
            if !failures.is_empty() && failures.iter().all(|failed| **failed) {
                return Ok(Vec::new());
            }
        }

        match cancel {
            Some(token) => {
                tokio::select! {
                    biased;
                    () = token.cancelled() => return Err(BlossomError::Cancelled),
                    changed = changes.changed() => {
                        if changed.is_err() {
                            return Ok(Vec::new());
                        }
                    }
                }
            }
            None => {
                if changes.changed().await.is_err() {
                    return Ok(Vec::new());
                }
            }
        }
    }
}
