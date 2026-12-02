//! A presentation of an existing attributed group query, without another query or read path.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};

use fava_live::{Changes, Live};
use fava_primitives::{PublicKey, RelayUrl};
use fava_relay::{Connection, ReqState};
use fava_simple_groups::{SimpleGroup, SimpleGroupMetadata};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};
use serde_json::json;

use super::super::objects::app;
use super::super::params;
use crate::bindings::card::{
    AMBER, BAR, BG, BLUE, DIM, FG, GREEN, RED, Selection, badge, blank, bold, count, host, row,
    short_id, styled,
};
use crate::module::{Failure, Function, TypeBinding};
use crate::query::Started;
use crate::value::{AppObject, LiveView, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

type Attributed = (PublicKey, SimpleGroup, Option<SimpleGroupMetadata>);
type Rows = BTreeSet<Attributed>;

const SHOWN: usize = 6;

pub(super) fn binding() -> TypeBinding {
    TypeBinding::new(
        "SimpleGroupListWidget",
        vec![Function::sync(
            "new",
            None,
            params![("list", "&ValueSubscription<(PublicKey, SimpleGroup, Option<SimpleGroupMetadata>)>")],
            "REPL only: fn new(list: &ValueSubscription<(PublicKey, SimpleGroup, Option<SimpleGroupMetadata>)>) -> SimpleGroupListWidget",
            "Displays an existing attributed group list with names, relay hosts and contributing people. Retains the same native operation, without starting another query.",
            |call| {
                let Value::Native(Native::ValueSubscription(started)) = call.arg(0) else {
                    return Err(Failure::repl("expected a started attributed group list from `.with_metadata($fava).start()`"));
                };
                if started.set_view().live::<Rows>().is_none() {
                    return Err(Failure::repl("expected a started attributed group list from `.with_metadata($fava).start()`"));
                }
                Ok(app(GroupList { started: Arc::new(Presentation::new(started.clone())) }))
            },
        )],
    )
    .with_widget(GroupListCard)
}

struct GroupList {
    started: Arc<Presentation>,
}

struct Presentation {
    _started: Started,
    snapshot: Live<Snapshot>,
}

impl Presentation {
    fn new(started: Started) -> Self {
        let groups = started
            .set_view()
            .live::<Rows>()
            .expect("group-list binding checked its native row type")
            .map(Snapshot::groups);
        let requests = started.requests().map(|requests| {
            requests
                .iter()
                .map(|request| {
                    let relay = request.relay.url().clone();
                    request
                        .progress
                        .zip(&request.relay.connection())
                        .zip(&request.relay.connect_error())
                        .map(move |(state, error)| {
                            let (progress, connection) = state.as_ref();
                            Request {
                                relay: relay.clone(),
                                state: progress.state.clone(),
                                eose: progress.eose,
                                connection: **connection,
                                error: error.as_ref().as_ref().map(ToString::to_string),
                            }
                        })
                })
                .collect::<Vec<_>>()
        });
        let snapshot = groups
            .zip(&requests.all())
            .map(|(groups, requests)| Snapshot {
                groups: groups.as_ref().clone(),
                requests: requests
                    .iter()
                    .map(|request| request.as_ref().clone())
                    .collect(),
            });
        Self {
            _started: started,
            snapshot,
        }
    }
}

impl AppObject for GroupList {
    fn type_name(&self) -> &'static str {
        "SimpleGroupListWidget"
    }

    fn is_clone(&self) -> bool {
        false
    }

    fn render(&self) -> serde_json::Value {
        let snapshot = self.started.snapshot.snapshot();
        json!({ "groups": snapshot.groups.len(), "people": snapshot.people() })
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.started.snapshot.changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Clone, Default)]
struct GroupRow {
    people: BTreeSet<PublicKey>,
    metadata: Option<SimpleGroupMetadata>,
}

#[derive(Clone)]
struct Request {
    relay: RelayUrl,
    state: ReqState,
    eose: bool,
    connection: Connection,
    error: Option<String>,
}

#[derive(Clone, Default)]
struct Snapshot {
    groups: BTreeMap<SimpleGroup, GroupRow>,
    requests: Vec<Request>,
}

impl Snapshot {
    fn groups(rows: &Rows) -> BTreeMap<SimpleGroup, GroupRow> {
        let mut groups = BTreeMap::<SimpleGroup, GroupRow>::new();
        for (person, group, metadata) in rows {
            let entry = groups.entry(group.clone()).or_default();
            entry.people.insert(*person);
            if entry.metadata.is_none() {
                entry.metadata = metadata.clone();
            }
        }
        groups
    }

    fn people(&self) -> usize {
        self.groups
            .values()
            .flat_map(|group| group.people.iter())
            .collect::<BTreeSet<_>>()
            .len()
    }

    fn problems(&self) -> BTreeSet<String> {
        self.requests
            .iter()
            .filter_map(|request| {
                let message = match &request.state {
                    ReqState::Closed(message) => Some(format!("closed: {message}")),
                    _ => match request.connection {
                        Connection::Retrying => Some(format!(
                            "retrying: {}",
                            request.error.as_deref().unwrap_or("connection failed")
                        )),
                        Connection::Disconnected => Some("disconnected".to_owned()),
                        _ => None,
                    },
                }?;
                Some(format!("{}: {message}", host(&request.relay)))
            })
            .collect()
    }

    fn problem_rows(&self) -> usize {
        let count = self.problems().len();
        count.min(2) + usize::from(count > 2)
    }
}

/// The screen retains only a weak handle and its last presentation.
struct Facts {
    started: Weak<Presentation>,
    snapshot: Arc<Snapshot>,
    viewport: Arc<Mutex<Viewport>>,
}

/// Only the normal screen data wake reads the native view; animation draws a plain frame.
struct Reading {
    started: Weak<Presentation>,
    last: Mutex<Arc<Snapshot>>,
    viewport: Arc<Mutex<Viewport>>,
}

struct Viewport {
    offset: usize,
    shown: usize,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            offset: 0,
            shown: SHOWN,
        }
    }
}

impl Facts {
    fn snapshot(&self) -> (Arc<Snapshot>, bool) {
        (self.snapshot.clone(), self.started.strong_count() == 0)
    }
}

impl Reading {
    fn read(&self) -> Value {
        let mut last = self.last.lock().expect("group-list card poisoned");
        if let Some(started) = self.started.upgrade() {
            *last = started.snapshot.snapshot();
        }
        app(Facts {
            started: self.started.clone(),
            snapshot: last.clone(),
            viewport: self.viewport.clone(),
        })
    }

    fn changes(&self) -> Vec<Changes> {
        self.started
            .upgrade()
            .map_or_else(Vec::new, |started| vec![started.snapshot.changes()])
    }
}

impl AppObject for Facts {
    fn type_name(&self) -> &'static str {
        "SimpleGroupListWidget"
    }

    fn render(&self) -> serde_json::Value {
        json!("SimpleGroupListWidget")
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct GroupListCard;

impl GroupListCard {
    fn lines(
        snapshot: &Snapshot,
        dropped: bool,
        focus: Option<usize>,
        width: usize,
        offset: usize,
        shown: usize,
    ) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge("groups", BLUE),
                Span::raw("  "),
                bold("Groups of followed people", FG),
            ],
            vec![styled(
                format!(
                    "{} · {} ",
                    count(snapshot.groups.len(), "group"),
                    people(snapshot.people())
                ),
                DIM,
            )],
            width,
            selection.background(0, BAR),
        )];
        let answered = snapshot
            .requests
            .iter()
            .filter(|request| request.eose)
            .count();
        let pending = snapshot
            .requests
            .iter()
            .filter(|request| matches!(request.state, ReqState::Pending))
            .count();
        let closed = snapshot
            .requests
            .iter()
            .filter(|request| matches!(request.state, ReqState::Closed(_)))
            .count();
        let unavailable = snapshot
            .requests
            .iter()
            .filter(|request| {
                matches!(
                    request.connection,
                    Connection::Disconnected | Connection::Retrying
                )
            })
            .map(|request| &request.relay)
            .collect::<BTreeSet<_>>()
            .len();
        let (status, colour) = if dropped {
            ("query dropped".to_owned(), DIM)
        } else if snapshot.requests.is_empty() {
            ("No active relay requests".to_owned(), DIM)
        } else {
            (
                format!(
                    "Requests: {answered}/{} EOSE · {pending} pending · {closed} closed · {unavailable} offline hosts",
                    snapshot.requests.len()
                ),
                if closed > 0 || unavailable > 0 {
                    RED
                } else if answered == snapshot.requests.len() {
                    GREEN
                } else {
                    AMBER
                },
            )
        };
        lines.push(row(
            vec![styled(format!("  {status}"), colour)],
            Vec::new(),
            width,
            BG,
        ));
        lines.push(blank(width));
        if snapshot.groups.is_empty() {
            lines.push(row(
                vec![styled("  No matching groups yet", DIM)],
                Vec::new(),
                width,
                BG,
            ));
        }
        let mut groups = snapshot.groups.iter().collect::<Vec<_>>();
        groups.sort_by_key(|(group, state)| {
            (
                state.metadata.is_none(),
                state
                    .metadata
                    .as_ref()
                    .and_then(|metadata| metadata.name.as_deref())
                    .unwrap_or(group.id())
                    .to_lowercase(),
                *group,
            )
        });
        let offset = offset.min(groups.len().saturating_sub(shown));
        for (group, state) in groups.iter().skip(offset).take(shown).copied() {
            let name = state
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.name.as_deref())
                .filter(|name| !name.is_empty())
                .unwrap_or(group.id());
            lines.push(row(
                vec![bold(format!("  {name}"), FG)],
                vec![styled(
                    format!("{} ", count(state.people.len(), "follow")),
                    BLUE,
                )],
                width,
                BG,
            ));
            let relays = group
                .relays()
                .iter()
                .map(host)
                .collect::<Vec<_>>()
                .join(", ");
            let metadata = if state.metadata.is_none() {
                " · metadata unavailable"
            } else {
                ""
            };
            lines.push(row(
                vec![styled(
                    format!("  {} @ {relays}{metadata}", group.id()),
                    DIM,
                )],
                Vec::new(),
                width,
                BG,
            ));
            let people = state
                .people
                .iter()
                .map(|person| short_id(&person.to_hex()))
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(row(
                vec![styled(format!("  Follows: {people}"), DIM)],
                Vec::new(),
                width,
                BG,
            ));
        }
        if snapshot.groups.len() > shown {
            lines.push(row(
                vec![styled(
                    format!(
                        "  Groups {}–{} of {} · PgUp/PgDn to browse",
                        offset + 1,
                        (offset + shown).min(snapshot.groups.len()),
                        snapshot.groups.len()
                    ),
                    DIM,
                )],
                Vec::new(),
                width,
                BG,
            ));
        }
        let problems = snapshot.problems();
        for problem in problems.iter().take(2) {
            lines.push(row(
                vec![styled(format!("  {problem}"), RED)],
                Vec::new(),
                width,
                BG,
            ));
        }
        if problems.len() > 2 {
            lines.push(row(
                vec![styled(
                    format!(
                        "  … {} more relay problems; inspect traffic chips",
                        problems.len() - 2
                    ),
                    RED,
                )],
                Vec::new(),
                width,
                BG,
            ));
        }
        lines
    }
}

impl Widget for GroupListCard {
    type State = Facts;

    fn state(value: &Value) -> Option<&Facts> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref(),
            _ => None,
        }
    }

    fn kept(&self, value: &Value) -> Option<Value> {
        let Value::Native(Native::App(object)) = value else {
            return None;
        };
        let list = object.as_any().downcast_ref::<GroupList>()?;
        let reading = Arc::new(Reading {
            started: Arc::downgrade(&list.started),
            last: Mutex::new(list.started.snapshot.snapshot()),
            viewport: Arc::new(Mutex::new(Viewport::default())),
        });
        let reader = reading.clone();
        Some(Value::Native(Native::Live(LiveView::changing(
            move || reader.read(),
            move || reading.changes(),
        ))))
    }

    fn chip(&self, facts: &Facts, _: Pulse) -> Vec<Span<'static>> {
        let (snapshot, _) = facts.snapshot();
        vec![
            bold("▦", BLUE),
            styled(format!(" {}", snapshot.groups.len()), FG),
        ]
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, facts: &Facts, _: usize, _: u16) -> u16 {
        let groups = facts.snapshot.groups.len();
        let rows =
            3 + if groups == 0 {
                1
            } else {
                groups.min(SHOWN) * 3
            } + usize::from(groups > SHOWN)
                + facts.snapshot.problem_rows();
        u16::try_from(rows).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        facts: &Facts,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        let (snapshot, dropped) = facts.snapshot();
        let mut viewport = facts.viewport.lock().expect("group-list viewport poisoned");
        // Reserve native request/error rows and the range footer before choosing a page.
        let available = usize::from(area.height).saturating_sub(3 + snapshot.problem_rows());
        let whole = (available / 3).clamp(1, SHOWN);
        viewport.shown = if snapshot.groups.len() <= whole {
            whole
        } else {
            (available.saturating_sub(1) / 3).clamp(1, SHOWN)
        };
        viewport.offset = viewport
            .offset
            .min(snapshot.groups.len().saturating_sub(viewport.shown));
        Paragraph::new(Self::lines(
            &snapshot,
            dropped,
            focus,
            usize::from(area.width),
            viewport.offset,
            viewport.shown,
        ))
        .render(area, buffer);
    }

    fn rows(&self, _: &Facts, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![
                Action::new('d', "drop view", format!("drop({variable})")),
                Action::new('x', "hide", format!("/hide {variable}")),
            ],
        }]
    }

    fn done(&self, facts: &Facts) -> bool {
        facts.started.upgrade().is_none()
    }

    fn summary(&self, facts: &Facts) -> Vec<Span<'static>> {
        let (snapshot, _) = facts.snapshot();
        vec![Span::raw(format!(
            "{}, {}",
            count(snapshot.groups.len(), "group"),
            people(snapshot.people())
        ))]
    }

    fn key(&self, facts: &Facts, key: crossterm::event::KeyCode) -> bool {
        use crossterm::event::KeyCode;
        let (snapshot, _) = facts.snapshot();
        let mut viewport = facts.viewport.lock().expect("group-list viewport poisoned");
        let last = snapshot.groups.len().saturating_sub(viewport.shown);
        viewport.offset = viewport.offset.min(last);
        viewport.offset = match key {
            KeyCode::PageDown => viewport.offset.saturating_add(viewport.shown).min(last),
            KeyCode::PageUp => viewport.offset.saturating_sub(viewport.shown),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return false,
        };
        true
    }
}

fn people(number: usize) -> String {
    if number == 1 {
        "1 person".to_owned()
    } else {
        format!("{number} people")
    }
}

#[cfg(test)]
pub(super) fn render_for_test(value: &Value, width: u16) -> String {
    let kept = frame(GroupListCard.kept(value).expect("group-list widget value"));
    let facts = GroupListCard::state(&kept).unwrap();
    let height = GroupListCard.height(facts, 0, width);
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    GroupListCard.draw(
        facts,
        Pulse::new(std::time::Duration::ZERO),
        0,
        None,
        area,
        &mut buffer,
    );
    buffer
        .content
        .chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
fn frame(value: Value) -> Value {
    match value {
        Value::Native(Native::Live(view)) => view.read(),
        value => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Query;
    use fava::LiveQuery;
    use fava_test_support::TestAccount;

    fn text(snapshot: &Snapshot) -> String {
        GroupListCard::lines(snapshot, false, None, 120, 0, SHOWN)
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn display_groups_full_handles_and_retains_each_contributing_person() {
        let alice = TestAccount::new("group-widget-alice").public_key();
        let bob = TestAccount::new("group-widget-bob").public_key();
        let first = SimpleGroup::new("pizza", ["wss://first.example"]).unwrap();
        let second = SimpleGroup::new("pizza", ["wss://second.example"]).unwrap();
        let rows = BTreeSet::from([
            (alice, first.clone(), None),
            (bob, first.clone(), None),
            (alice, second.clone(), None),
        ]);
        let snapshot = Snapshot {
            groups: Snapshot::groups(&rows),
            requests: Vec::new(),
        };
        assert_eq!(snapshot.groups.len(), 2);
        assert_eq!(snapshot.groups[&first].people, BTreeSet::from([alice, bob]));
        assert_eq!(snapshot.groups[&second].people, BTreeSet::from([alice]));
        let drawn = text(&snapshot);
        for expected in [
            "2 groups · 2 people",
            "pizza @ first.example",
            "pizza @ second.example",
            "metadata unavailable",
            "2 follows",
            &short_id(&alice.to_hex()),
            &short_id(&bob.to_hex()),
        ] {
            assert!(drawn.contains(expected), "missing {expected}:\n{drawn}");
        }
        assert!(!drawn.contains("\"person\""));
        assert!(!drawn.contains("\"metadata\""));
    }

    #[tokio::test]
    async fn screen_retains_no_query_holder_after_the_actual_variables_drop() {
        let started = Query::new(
            LiveQuery::<Attributed>::empty(),
            |_| Value::Null,
            |_| Err("unused".to_owned()),
        )
        .start();
        let weak = started.downgrade();
        let widget = app(GroupList {
            started: Arc::new(Presentation::new(started.clone())),
        });
        let Value::Native(Native::Live(view)) = GroupListCard.kept(&widget).unwrap() else {
            panic!("expected kept live presentation");
        };
        let kept = view.read();
        let facts = GroupListCard::state(&kept).unwrap();
        let changes = view.changes();
        drop(widget);
        assert!(
            GroupListCard.done(facts),
            "view card ends even while the original list remains bound"
        );
        assert!(weak.upgrade().is_some());
        drop(started);
        assert!(
            weak.upgrade().is_none(),
            "screen and change cursors must not retain the operation"
        );
        assert!(GroupListCard.done(facts));
        assert!(text(&facts.snapshot().0).contains("No matching groups yet"));
        drop(changes);
    }

    #[tokio::test]
    async fn retained_screen_cursors_do_not_keep_actual_native_requests_open() {
        use fava::{Fava, Filter};
        use fava_event_store::EventStore;
        use fava_event_store_memory::MemoryStoreBackend;
        use fava_publications_store_memory::MemoryPublicationStore;
        use fava_relay::ClientMessage;
        use fava_relay_pools::FavaRelayPools;
        use fava_router_app::AppRouter;
        use fava_transport_mock::MockTransport;
        use std::num::NonZeroUsize;
        use std::time::Duration;

        let transport = MockTransport::new();
        let url = RelayUrl::parse("wss://widget-lifetime.example").unwrap();
        let relay = transport.relay(&url);
        relay.stepped(true);
        relay.silent(true);
        let fava = Fava::builder(
            MemoryPublicationStore::new(),
            Arc::new(EventStore::new(MemoryStoreBackend::new(
                NonZeroUsize::new(100).unwrap(),
            ))),
            FavaRelayPools::builder(Arc::new(transport)),
        )
        .routers([AppRouter::build([url])])
        .build()
        .unwrap();
        let query = fava
            .subscribe(Filter::new().kinds(9))
            .flat_map(|_| Vec::<Attributed>::new());
        let started = Query::new(query, |_| Value::Null, |_| Err("unused".to_owned())).start();
        let widget = app(GroupList {
            started: Arc::new(Presentation::new(started.clone())),
        });
        let Value::Native(Native::Live(view)) = GroupListCard.kept(&widget).unwrap() else {
            panic!("expected kept live presentation");
        };
        let kept = view.read();
        let facts = GroupListCard::state(&kept).unwrap();
        tokio::time::timeout(Duration::from_secs(2), relay.next_connect())
            .await
            .unwrap()
            .accept();
        let request = tokio::time::timeout(Duration::from_secs(2), relay.next_write())
            .await
            .unwrap()
            .finish();
        let ClientMessage::Req {
            subscription_id: request_id,
            ..
        } = request
        else {
            panic!("expected native REQ");
        };
        let changes = view.changes();
        let before = facts.snapshot().0;
        let after = facts.snapshot().0;
        assert!(
            Arc::ptr_eq(&before, &after),
            "unchanged redraws share the native memoized presentation"
        );
        drop(started);
        drop(widget);
        assert!(GroupListCard.done(facts));
        let close = tokio::time::timeout(Duration::from_secs(2), relay.next_write()).await.expect("final actual holder must release native demand even while screen cursors remain held").finish();
        assert!(
            matches!(close, ClientMessage::Close { subscription_id } if subscription_id == request_id)
        );
        drop(changes);
    }

    #[tokio::test]
    async fn animation_uses_plain_frames_and_data_wakes_capture_updated_groups() {
        use fava_live::Value as LiveValue;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;
        let revision = LiveValue::new(0);
        let computes = Arc::new(AtomicUsize::new(0));
        let counted = computes.clone();
        let person = TestAccount::new("group-frame").public_key();
        let snapshot = revision.live().map(move |revision| {
            counted.fetch_add(1, Ordering::Relaxed);
            Snapshot {
                groups: Snapshot::groups(
                    &[(
                        person,
                        SimpleGroup::new(format!("frame{revision}"), ["wss://groups.example"])
                            .unwrap(),
                        None,
                    )]
                    .into(),
                ),
                requests: Vec::new(),
            }
        });
        let started = Query::new(
            LiveQuery::<Attributed>::empty(),
            |_| Value::Null,
            |_| Err("unused".to_owned()),
        )
        .start();
        let widget = app(GroupList {
            started: Arc::new(Presentation {
                _started: started,
                snapshot,
            }),
        });
        let Value::Native(Native::Live(view)) = GroupListCard.kept(&widget).unwrap() else {
            panic!("weak kept presentation must use normal live view");
        };
        let first = view.read();
        let facts = GroupListCard::state(&first).unwrap();
        let changes = view.changes();
        revision.set(1).unwrap();
        for _ in 0..10 {
            let area = Rect::new(0, 0, 100, 20);
            GroupListCard.chip(facts, Pulse::new(Duration::ZERO));
            GroupListCard.height(facts, 0, 100);
            GroupListCard.draw(
                facts,
                Pulse::new(Duration::ZERO),
                0,
                None,
                area,
                &mut Buffer::empty(area),
            );
            GroupListCard.key(facts, crossterm::event::KeyCode::Home);
        }
        assert_eq!(
            computes.load(Ordering::Relaxed),
            1,
            "animation and navigation must not read the changed native snapshot"
        );
        tokio::time::timeout(Duration::from_secs(1), crate::wait::any_changed(changes))
            .await
            .unwrap()
            .unwrap();
        let updated = view.read();
        let updated = GroupListCard::state(&updated).unwrap();
        assert_eq!(computes.load(Ordering::Relaxed), 2);
        assert!(
            updated
                .snapshot
                .groups
                .keys()
                .any(|group| group.id() == "frame1")
        );
        assert!(
            Arc::ptr_eq(&facts.viewport, &updated.viewport),
            "data frame replacement preserves navigation state"
        );
    }

    #[test]
    fn empty_and_closed_requests_are_honest_about_observed_state() {
        let empty = text(&Snapshot::default());
        assert!(empty.contains("No active relay requests"));
        assert!(empty.contains("No matching groups yet"));
        let closed = text(&Snapshot {
            groups: BTreeMap::new(),
            requests: vec![Request {
                relay: RelayUrl::parse("wss://groups.example").unwrap(),
                state: ReqState::Closed("auth-required".to_owned()),
                eose: false,
                connection: Connection::Connected,
                error: None,
            }],
        });
        assert!(closed.contains("0/1 EOSE · 0 pending · 1 closed"));
        assert!(closed.contains("groups.example: closed: auth-required"));
        let retrying = text(&Snapshot {
            groups: BTreeMap::new(),
            requests: vec![Request {
                relay: RelayUrl::parse("wss://offline.example").unwrap(),
                state: ReqState::Pending,
                eose: false,
                connection: Connection::Retrying,
                error: Some("connection refused".to_owned()),
            }],
        });
        assert!(retrying.contains("1 offline hosts"));
        assert!(retrying.contains("offline.example: retrying: connection refused"));
    }

    #[test]
    fn every_group_can_be_browsed_past_the_first_page() {
        use crossterm::event::KeyCode;
        let person = TestAccount::new("widget-paging").public_key();
        let rows = (0..14)
            .map(|index| {
                (
                    person,
                    SimpleGroup::new(format!("group{index:02}"), ["wss://groups.example"]).unwrap(),
                    None,
                )
            })
            .collect();
        let facts = Facts {
            started: Weak::new(),
            snapshot: Arc::new(Snapshot {
                groups: Snapshot::groups(&rows),
                requests: Vec::new(),
            }),
            viewport: Arc::new(Mutex::new(Viewport::default())),
        };
        let page = || {
            let viewport = facts.viewport.lock().unwrap();
            GroupListCard::lines(
                &facts.snapshot().0,
                false,
                None,
                120,
                viewport.offset,
                viewport.shown,
            )
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
        };
        assert!(page().contains("Groups 1–6 of 14"));
        GroupListCard.key(&facts, KeyCode::PageDown);
        assert!(page().contains("group06 @ groups.example"));
        GroupListCard.key(&facts, KeyCode::End);
        assert!(page().contains("group13 @ groups.example"));
        assert!(page().contains("Groups 9–14 of 14"));
        GroupListCard.key(&facts, KeyCode::Home);
        assert!(page().contains("group00 @ groups.example"));

        // The native screen may clip this card beside another expanded widget.
        // A short drawing must page by what was actually visible, skipping no groups.
        let draw = || {
            let area = Rect::new(0, 0, 100, 10);
            let mut buffer = Buffer::empty(area);
            GroupListCard.draw(
                &facts,
                Pulse::new(std::time::Duration::ZERO),
                0,
                None,
                area,
                &mut buffer,
            );
            buffer
                .content
                .chunks(100)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut seen = BTreeSet::new();
        for _ in 0..14 {
            let drawn = draw();
            for index in 0..14 {
                if drawn.contains(&format!("group{index:02} @ groups.example")) {
                    seen.insert(index);
                }
            }
            GroupListCard.key(&facts, KeyCode::PageDown);
        }
        assert_eq!(
            seen,
            (0..14).collect(),
            "short viewport must expose every group"
        );
    }
}
