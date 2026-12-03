//! An event transcript for a terminal mode, backed by its existing subscription collector.

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crossterm::event::KeyCode;
use fava::Fava;
use fava_live::{Changes, Live};
use fava_primitives::{Event, PublicKey};
use fava_profile::{FavaProfile, Profile};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::bindings::card::short_id;
use crate::convert;
use crate::module::{Failure, Function, TypeBinding};
use crate::render;
use crate::value::{AppObject, Collected, Native, Value};
use crate::widget::{Pulse, Widget};

use super::params;

pub(super) fn binding() -> TypeBinding {
    TypeBinding::new(
        "Transcript",
        vec![Function::sync(
            "new",
            None,
            params![("fava", "&Fava"), ("subscription", "Subscription")],
            "REPL only: fn new(fava: &Fava, subscription: Subscription) -> Transcript",
            "Displays authors (resolved from kind 0 profiles, falling back to shortened keys) and content from the subscription. A prompt mode owning this transcript stops the subscription when it ends.",
            |call| {
                let fava = call.convert(0, convert::fava)?.clone();
                let Value::Native(Native::Subscription(subscription)) = call.arg(1) else {
                    return Err(Failure::repl(
                        "argument `subscription: Subscription`: expected a subscription",
                    ));
                };
                let transcript = Transcript::new(fava, Arc::clone(subscription));
                Ok(Value::Native(Native::App(Arc::new(transcript))))
            },
        )],
    )
    .with_widget(TranscriptWidget)
}

type Events = Arc<[Arc<Event>]>;
type AuthorName = (PublicKey, Option<String>);
type ResolvedNames = Vec<Arc<AuthorName>>;
type Snapshot = (Arc<Events>, Arc<ResolvedNames>);

/// Collapses line breaks/tabs, strips control characters, and normalizes whitespace to one line.
fn sanitize_author(text: &str) -> Option<String> {
    let cleaned: String = text
        .chars()
        .map(|character| {
            if matches!(character, '\n' | '\r' | '\t') {
                ' '
            } else {
                character
            }
        })
        .filter(|character| !character.is_control())
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

fn build_view(fava: Fava, events: Live<Events>) -> Live<Snapshot> {
    let profiles: Mutex<HashMap<PublicKey, Live<AuthorName>>> = Mutex::new(HashMap::new());
    let runtime = tokio::runtime::Handle::try_current().ok();
    let author_names: Live<Vec<Live<AuthorName>>> = events.map(move |events| {
        let mut cache = profiles.lock().unwrap();
        let mut seen = HashSet::new();
        let mut handles = Vec::new();
        for event in events.iter() {
            let author = event.pubkey;
            if seen.insert(author) {
                let live = cache
                    .entry(author)
                    .or_insert_with(|| {
                        let _guard = runtime.as_ref().map(tokio::runtime::Handle::enter);
                        fava.profile(author).start().live().map(move |profile| {
                            let name = profile
                                .as_ref()
                                .and_then(Profile::name_to_show)
                                .and_then(|name| sanitize_author(&name));
                            (author, name)
                        })
                    })
                    .clone();
                handles.push(live);
            }
        }
        cache.retain(|author, _| seen.contains(author));
        handles
    });
    let resolved = author_names.all();
    events.zip(&resolved)
}

struct Active {
    subscription: Arc<Collected>,
    view: Live<Snapshot>,
}

struct Transcript {
    active: Mutex<Option<Active>>,
    page: Mutex<Page>,
}

impl Transcript {
    fn new(fava: Fava, subscription: Arc<Collected>) -> Self {
        let view = build_view(fava, subscription.events.clone());
        Self {
            active: Mutex::new(Some(Active { subscription, view })),
            page: Mutex::default(),
        }
    }

    fn stop(&self) {
        if let Some(active) = self.active.lock().unwrap().take() {
            active.subscription.subscription.stop();
            drop(active);
        }
    }

    fn page(&self, width: u16) -> std::sync::MutexGuard<'_, Page> {
        let view = self
            .active
            .lock()
            .unwrap()
            .as_ref()
            .map(|active| active.view.clone());
        let snapshot = view.map(|view| view.snapshot());
        let mut page = self.page.lock().unwrap();
        page.update(snapshot, width);
        page
    }
}

impl Drop for Transcript {
    fn drop(&mut self) {
        self.stop();
    }
}

impl AppObject for Transcript {
    fn type_name(&self) -> &'static str {
        "Transcript"
    }

    fn is_clone(&self) -> bool {
        false
    }

    fn render(&self) -> serde_json::Value {
        serde_json::json!("Transcript")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Default)]
struct Page {
    snapshot: Option<Arc<Snapshot>>,
    width: u16,
    rows: Vec<Line<'static>>,
    /// None follows the most recent messages. A page explicitly requested remains in place.
    top: Option<usize>,
    height: usize,
}

impl Page {
    fn update(&mut self, snapshot: Option<Arc<Snapshot>>, width: u16) {
        let Some(snapshot) = snapshot.or_else(|| self.snapshot.clone()) else {
            return;
        };
        if self.width == width
            && self
                .snapshot
                .as_ref()
                .is_some_and(|held| Arc::ptr_eq(held, &snapshot))
        {
            return;
        }

        let (events, names) = snapshot.as_ref();
        let author_names: HashMap<PublicKey, &str> = names
            .iter()
            .filter_map(|entry| entry.1.as_deref().map(|name| (entry.0, name)))
            .collect();

        let mut rows = Vec::new();
        // The collector already orders events newest first.
        for event in events.iter().rev() {
            let author = author_names
                .get(&event.pubkey)
                .copied()
                .map(str::to_owned)
                .unwrap_or_else(|| short_id(&event.pubkey.to_hex()));
            rows.extend(
                render::text(vec![
                    Span::styled(
                        format!("{author}: "),
                        Style::new().add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(event.content.clone()),
                ])
                .lines,
            );
        }
        self.rows = render::wrap(rows, width);
        self.snapshot = Some(snapshot);
        self.width = width;
    }

    fn tail(&self) -> usize {
        self.rows.len().saturating_sub(self.height)
    }

    fn top(&self) -> usize {
        self.top.unwrap_or_else(|| self.tail()).min(self.tail())
    }

    fn browse(&mut self, key: KeyCode) -> bool {
        let height = self.height.max(1);
        let top = match key {
            KeyCode::PageUp => self.top().saturating_sub(height),
            KeyCode::PageDown => self.top().saturating_add(height),
            _ => return false,
        };
        self.top = (top < self.tail()).then_some(top);
        true
    }
}

struct TranscriptWidget;

impl Widget for TranscriptWidget {
    type State = Transcript;

    fn state(value: &Value) -> Option<&Self::State> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref(),
            _ => None,
        }
    }

    fn chip(&self, _transcript: &Transcript, _pulse: Pulse) -> Vec<Span<'static>> {
        vec![Span::raw("≡")]
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, transcript: &Transcript, _tab: usize, width: u16) -> u16 {
        let page = transcript.page(width);
        u16::try_from(page.rows.len().max(1)).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        transcript: &Transcript,
        _pulse: Pulse,
        _tab: usize,
        _focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let mut page = transcript.page(area.width);
        page.height = usize::from(area.height);
        let start = page.top();
        let end = (start + page.height).min(page.rows.len());
        Paragraph::new(page.rows[start..end].to_vec()).render(area, buffer);
    }

    fn done(&self, transcript: &Transcript) -> bool {
        transcript.active.lock().unwrap().is_none()
    }

    fn summary(&self, _transcript: &Transcript) -> Vec<Span<'static>> {
        Vec::new()
    }

    fn changes(&self, transcript: &Transcript) -> Vec<Changes> {
        let view = transcript
            .active
            .lock()
            .unwrap()
            .as_ref()
            .map(|active| active.view.clone());
        view.map_or_else(Vec::new, |view| vec![view.changes()])
    }

    fn key(&self, transcript: &Transcript, key: KeyCode) -> bool {
        transcript.page.lock().unwrap().browse(key)
    }

    fn detach(&self, transcript: &Transcript) {
        transcript.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::num::NonZeroUsize;
    use std::time::Duration;

    use fava::Filter;
    use fava_event_builder::{EventBuilder, EventBuilderExt};
    use fava_event_store::EventStore;
    use fava_event_store_memory::MemoryStoreBackend;
    use fava_primitives::{RelayUrl, Timestamp};
    use fava_publications_store_memory::MemoryPublicationStore;
    use fava_relay::{ClientMessage, RelayMessage};
    use fava_relay_pools::FavaRelayPools;
    use fava_router_app::AppRouter;
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    use crate::collect::Subscribing;

    use super::*;

    async fn sign(account: &TestAccount, draft: impl Into<EventBuilder>) -> Event {
        account
            .sign(
                draft
                    .into()
                    .finalize(account.public_key())
                    .expect("draft finalizes"),
            )
            .await
    }

    fn rows_text(transcript: &Transcript) -> Vec<String> {
        transcript
            .page(120)
            .rows
            .iter()
            .map(Line::to_string)
            .collect()
    }

    #[test]
    fn browse_retained_rows_and_follow_the_tail_again() {
        let mut page = Page {
            rows: (0..9).map(|i| Line::from(i.to_string())).collect(),
            height: 3,
            ..Page::default()
        };
        assert_eq!(page.top(), 6);
        assert!(page.browse(KeyCode::PageUp));
        assert_eq!(page.top(), 3);
        page.rows.push(Line::from("9"));
        assert_eq!(page.top(), 3);
        assert!(page.browse(KeyCode::PageUp));
        assert_eq!(page.top(), 0);
        for _ in 0..3 {
            assert!(page.browse(KeyCode::PageDown));
        }
        assert_eq!(page.top(), 7);
        assert!(page.top.is_none());
    }

    #[test]
    fn sanitize_author_strips_controls_and_rejects_blank_names() {
        assert_eq!(
            sanitize_author("  Alice\n\tSmith  ").as_deref(),
            Some("Alice Smith")
        );
        assert_eq!(sanitize_author("\x07\n\t  "), None);
        assert_eq!(sanitize_author("Bob\r\n").as_deref(), Some("Bob"));
    }

    #[tokio::test]
    async fn transcript_resolves_profiles_reactively_and_tears_down_on_stop() {
        let transport = MockTransport::new();
        let url = RelayUrl::parse("wss://transcript-test.example").unwrap();
        let relay = transport.relay(&url);
        relay.stepped(true);
        relay.silent(true);

        let fava = Fava::builder(
            MemoryPublicationStore::new(),
            Arc::new(EventStore::new(MemoryStoreBackend::new(
                NonZeroUsize::new(100).unwrap(),
            ))),
            FavaRelayPools::builder(Arc::new(transport)).req_debounce(Duration::ZERO),
        )
        .routers([AppRouter::build([url.clone()])])
        .build()
        .unwrap();

        let alice = TestAccount::new("transcript-alice");
        let bob = TestAccount::new("transcript-bob");
        let alice_short = short_id(&alice.public_key().to_hex());
        let bob_short = short_id(&bob.public_key().to_hex());

        let (subscription, events, conversation) =
            Subscribing::new(&fava, vec![Filter::new().kinds(9)]).start();
        let collected = Arc::new(Collected::new(subscription, events, conversation));
        let transcript = Transcript::new(fava.clone(), collected);
        let widget = TranscriptWidget;
        let mut cursors = widget.changes(&transcript);
        assert_eq!(cursors.len(), 1);

        // Relay accepts the connection and receives the kind-9 chat REQ.
        tokio::time::timeout(Duration::from_secs(2), relay.next_connect())
            .await
            .unwrap()
            .accept();
        let chat_req = tokio::time::timeout(Duration::from_secs(2), relay.next_write())
            .await
            .unwrap()
            .finish();
        let ClientMessage::Req {
            subscription_id: chat_sub_id,
            ..
        } = chat_req
        else {
            panic!("expected chat REQ, got {chat_req:?}");
        };
        relay
            .reply(RelayMessage::Eose {
                subscription_id: chat_sub_id.clone(),
            })
            .await;

        // First message from Alice arrives before any kind:0 exists -> falls back to short pubkey.
        let msg1 = sign(
            &alice,
            EventBuilder::new()
                .kind(9)
                .set_content("hello from alice")
                .created_at(Timestamp::from_secs(100)),
        )
        .await;
        relay
            .reply(RelayMessage::Event {
                subscription_id: chat_sub_id.clone(),
                event: msg1,
            })
            .await;
        tokio::time::timeout(Duration::from_secs(2), cursors[0].changed())
            .await
            .expect("chat event must wake transcript")
            .unwrap();
        assert_eq!(
            rows_text(&transcript),
            vec![format!("{alice_short}: hello from alice")]
        );

        // Transcript subscribes once to Alice's kind:0 on the relay.
        let alice_profile_req = tokio::time::timeout(Duration::from_secs(2), relay.next_write())
            .await
            .expect("transcript must open kind:0 REQ for Alice")
            .finish();
        let ClientMessage::Req {
            subscription_id: alice_profile_sub_id,
            filters: alice_filters,
        } = alice_profile_req
        else {
            panic!("expected Alice kind:0 REQ, got {alice_profile_req:?}");
        };
        assert_eq!(alice_filters.len(), 1);
        assert_eq!(alice_filters[0].kinds, Some(BTreeSet::from([0])));
        assert_eq!(
            alice_filters[0].authors,
            Some(BTreeSet::from([alice.public_key()]))
        );

        // A second message from Alice reuses her existing kind:0 subscription without opening another REQ.
        let msg2 = sign(
            &alice,
            EventBuilder::new()
                .kind(9)
                .set_content("second message")
                .created_at(Timestamp::from_secs(101)),
        )
        .await;
        relay
            .reply(RelayMessage::Event {
                subscription_id: chat_sub_id.clone(),
                event: msg2,
            })
            .await;
        tokio::time::timeout(Duration::from_secs(2), cursors[0].changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            rows_text(&transcript),
            vec![
                format!("{alice_short}: hello from alice"),
                format!("{alice_short}: second message"),
            ]
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(80), relay.next_write())
                .await
                .is_err(),
            "second message from same author must not open a duplicate kind:0 REQ"
        );

        // Alice's kind:0 arrives later -> transcript wakes and re-renders both rows with sanitized name.
        let alice_profile = sign(
            &alice,
            Profile::new()
                .set_display_name("Alice\n\tWonderland")
                .set_name("alice_handle")
                .created_at(Timestamp::from_secs(200)),
        )
        .await;
        relay
            .reply(RelayMessage::Event {
                subscription_id: alice_profile_sub_id.clone(),
                event: alice_profile,
            })
            .await;
        tokio::time::timeout(Duration::from_secs(2), cursors[0].changed())
            .await
            .expect("kind:0 arrival must wake transcript")
            .unwrap();
        assert_eq!(
            rows_text(&transcript),
            vec![
                "Alice Wonderland: hello from alice".to_owned(),
                "Alice Wonderland: second message".to_owned(),
            ]
        );

        // Bob sends a message (no kind:0) -> renders with pubkey fallback alongside Alice's resolved name.
        let msg3 = sign(
            &bob,
            EventBuilder::new()
                .kind(9)
                .set_content("hey alice")
                .created_at(Timestamp::from_secs(102)),
        )
        .await;
        relay
            .reply(RelayMessage::Event {
                subscription_id: chat_sub_id.clone(),
                event: msg3,
            })
            .await;
        tokio::time::timeout(Duration::from_secs(2), cursors[0].changed())
            .await
            .unwrap()
            .unwrap();
        let bob_profile_req = tokio::time::timeout(Duration::from_secs(2), relay.next_write())
            .await
            .expect("transcript must open kind:0 REQ for Bob")
            .finish();
        let ClientMessage::Req {
            subscription_id: bob_profile_sub_id,
            filters: bob_filters,
        } = bob_profile_req
        else {
            panic!("expected Bob kind:0 REQ, got {bob_profile_req:?}");
        };
        assert_eq!(bob_filters[0].kinds, Some(BTreeSet::from([0])));
        assert_eq!(
            bob_filters[0].authors,
            Some(BTreeSet::from([bob.public_key()]))
        );
        assert_eq!(
            rows_text(&transcript),
            vec![
                "Alice Wonderland: hello from alice".to_owned(),
                "Alice Wonderland: second message".to_owned(),
                format!("{bob_short}: hey alice"),
            ]
        );

        // Alice edits her profile mid-chat -> transcript wakes and re-renders with updated name.
        let alice_updated = sign(
            &alice,
            Profile::new()
                .set_name("Alice v2")
                .created_at(Timestamp::from_secs(201)),
        )
        .await;
        relay
            .reply(RelayMessage::Event {
                subscription_id: alice_profile_sub_id.clone(),
                event: alice_updated,
            })
            .await;
        tokio::time::timeout(Duration::from_secs(2), cursors[0].changed())
            .await
            .expect("kind:0 update must wake transcript")
            .unwrap();
        assert_eq!(
            rows_text(&transcript),
            vec![
                "Alice v2: hello from alice".to_owned(),
                "Alice v2: second message".to_owned(),
                format!("{bob_short}: hey alice"),
            ]
        );

        // Detaching / stopping tears down the chat subscription AND every kind:0 subscription cleanly.
        assert!(!widget.done(&transcript));
        widget.detach(&transcript);
        assert!(widget.done(&transcript));

        let mut closed = HashSet::new();
        for _ in 0..3 {
            let msg = tokio::time::timeout(Duration::from_secs(2), relay.next_write())
                .await
                .expect("stop() must send CLOSE for chat and all kind:0 REQs")
                .finish();
            let ClientMessage::Close { subscription_id } = msg else {
                panic!("expected CLOSE on teardown, got {msg:?}");
            };
            closed.insert(subscription_id);
        }
        assert_eq!(
            closed,
            HashSet::from([chat_sub_id, alice_profile_sub_id, bob_profile_sub_id])
        );
        // Retained page remains safely readable after stop().
        assert_eq!(rows_text(&transcript).len(), 3);
    }
}
