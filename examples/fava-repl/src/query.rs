//! Native query descriptions and handles, with typed value conversion supplied by modules.

use std::any::Any;
use std::sync::{Arc, Weak};
use std::time::Duration;

use fava::{
    Backfill, By, LatestQuery, LatestSubscription, LiveQuery, RelayRequest, Session,
    ValueSubscription,
};
use fava_live::{Changes, Live};
use fava_primitives::{Event, EventId, PublicKey, RelayUrl};

use crate::convert;
use crate::value::{LiveView, Native, Value};

#[derive(Clone)]
pub enum Mapping {
    Keys(Reader<PublicKey>),
    Ids(Reader<EventId>),
    Texts(Reader<String>),
}
pub type Reader<T> = Arc<dyn Fn(&Event) -> Vec<T> + Send + Sync>;
impl Mapping {
    pub fn keys<I: IntoIterator<Item = PublicKey> + 'static>(f: fn(&Event) -> I) -> Self {
        Self::Keys(Arc::new(move |event| f(event).into_iter().collect()))
    }
    pub fn ids<I: IntoIterator<Item = EventId> + 'static>(f: fn(&Event) -> I) -> Self {
        Self::Ids(Arc::new(move |event| f(event).into_iter().collect()))
    }
    pub fn texts<I: IntoIterator<Item = String> + 'static>(f: fn(&Event) -> I) -> Self {
        Self::Texts(Arc::new(move |event| f(event).into_iter().collect()))
    }
}

type Render<T> = Arc<dyn Fn(&T) -> Value + Send + Sync>;
type Convert<T> = Arc<dyn Fn(&Value) -> Result<T, String> + Send + Sync>;

#[derive(Clone)]
pub struct Query(Arc<dyn Description>);
trait Description: Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn start(&self, by: Option<By>) -> Started;
    fn union(&self, other: &Query) -> Result<Query, String>;
    fn select(&self, other: &Value, without: bool) -> Result<Query, String>;
    fn on_relays(&self, relays: Vec<RelayUrl>) -> Query;
    fn only_on_relays(&self, relays: Vec<RelayUrl>) -> Query;
    fn use_relays(&self, use_relays: bool) -> Query;
    fn with_session(&self, session: Session) -> Query;
    fn skip_cache(&self) -> Query;
}
struct TypedQuery<T> {
    query: LiveQuery<T>,
    render: Render<T>,
    convert: Convert<T>,
}
impl Query {
    pub(crate) fn new<T: Ord + Clone + Send + Sync + 'static>(
        query: LiveQuery<T>,
        render: impl Fn(&T) -> Value + Send + Sync + 'static,
        convert: impl Fn(&Value) -> Result<T, String> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(TypedQuery {
            query,
            render: Arc::new(render),
            convert: Arc::new(convert),
        }))
    }
    pub(crate) fn keys(query: LiveQuery<PublicKey>) -> Self {
        Self::new(
            query,
            |key| Value::Native(Native::PublicKey(*key)),
            convert::public_key,
        )
    }
    pub(crate) fn ids(query: LiveQuery<EventId>) -> Self {
        Self::new(query, |id| Value::Text(id.to_hex()), convert::event_id)
    }
    pub(crate) fn texts(query: LiveQuery<String>) -> Self {
        Self::new(query, |text| Value::Text(text.clone()), convert::text)
    }
    pub(crate) fn get<T: Send + Sync + 'static>(&self) -> Option<LiveQuery<T>> {
        self.0.as_any().downcast_ref::<LiveQuery<T>>().cloned()
    }
    pub(crate) fn start(&self) -> Started {
        self.0.start(None)
    }
    pub(crate) fn sorted(&self, by: By) -> Sorted {
        Sorted {
            query: self.clone(),
            by,
        }
    }
    pub(crate) fn union(&self, other: &Self) -> Result<Self, String> {
        self.0.union(other)
    }
    pub(crate) fn select(&self, other: &Value, without: bool) -> Result<Self, String> {
        self.0.select(other, without)
    }
    pub(crate) fn on_relays(&self, relays: Vec<RelayUrl>) -> Self {
        self.0.on_relays(relays)
    }
    pub(crate) fn only_on_relays(&self, relays: Vec<RelayUrl>) -> Self {
        self.0.only_on_relays(relays)
    }
    pub(crate) fn use_relays(&self, use_relays: bool) -> Self {
        self.0.use_relays(use_relays)
    }
    pub(crate) fn with_session(&self, session: Session) -> Self {
        self.0.with_session(session)
    }
    pub(crate) fn skip_cache(&self) -> Self {
        self.0.skip_cache()
    }
}
impl<T: Ord + Clone + Send + Sync + 'static> Description for TypedQuery<T> {
    fn as_any(&self) -> &dyn Any {
        &self.query
    }
    fn start(&self, by: Option<By>) -> Started {
        match by {
            None => {
                let started = self.query.clone().start();
                let render = self.render.clone();
                let live = LiveView::new(started.live(), move |set| {
                    Value::List(set.iter().map(|v| render(v)).collect())
                });
                Started(Arc::new(TypedStarted {
                    started,
                    view: live.clone(),
                    set: live,
                    sorted: false,
                }))
            }
            Some(by) => {
                let started = self.query.clone().sorted(by).start();
                let render = self.render.clone();
                let live = LiveView::new(started.live(), move |rows| {
                    Value::List(
                        rows.iter()
                            .map(|(v, seen)| {
                                Value::Object(
                                    [
                                        ("value".to_owned(), render(v)),
                                        ("events".to_owned(), Value::from_json(seen.events.into())),
                                        (
                                            "newest".to_owned(),
                                            Value::from_json(seen.newest.as_secs().into()),
                                        ),
                                        (
                                            "oldest".to_owned(),
                                            Value::from_json(seen.oldest.as_secs().into()),
                                        ),
                                    ]
                                    .into(),
                                )
                            })
                            .collect(),
                    )
                });
                let render = self.render.clone();
                let set = LiveView::new(started.set(), move |set| {
                    Value::List(set.iter().map(|v| render(v)).collect())
                });
                Started(Arc::new(TypedStarted {
                    started,
                    view: live,
                    set,
                    sorted: true,
                }))
            }
        }
    }
    fn union(&self, other: &Query) -> Result<Query, String> {
        let other = other
            .get::<T>()
            .ok_or("union requires queries of the same value type")?;
        Ok(Query(Arc::new(Self {
            query: self.query.clone().union(other),
            render: self.render.clone(),
            convert: self.convert.clone(),
        })))
    }
    fn select(&self, other: &Value, without: bool) -> Result<Query, String> {
        let parts = convert::values(other, |v| (self.convert)(v))?;
        let query = parts.apply(|parts| {
            if without {
                self.query.clone().without(parts)
            } else {
                self.query.clone().intersect(parts)
            }
        });
        Ok(Query(Arc::new(Self {
            query,
            render: self.render.clone(),
            convert: self.convert.clone(),
        })))
    }
    fn on_relays(&self, relays: Vec<RelayUrl>) -> Query {
        Query(Arc::new(Self {
            query: self.query.clone().on_relays(relays),
            render: self.render.clone(),
            convert: self.convert.clone(),
        }))
    }
    fn only_on_relays(&self, relays: Vec<RelayUrl>) -> Query {
        Query(Arc::new(Self {
            query: self.query.clone().only_on_relays(relays),
            render: self.render.clone(),
            convert: self.convert.clone(),
        }))
    }
    fn use_relays(&self, use_relays: bool) -> Query {
        Query(Arc::new(Self {
            query: self.query.clone().use_relays(use_relays),
            render: self.render.clone(),
            convert: self.convert.clone(),
        }))
    }
    fn with_session(&self, session: Session) -> Query {
        Query(Arc::new(Self {
            query: self.query.clone().with_session(session),
            render: self.render.clone(),
            convert: self.convert.clone(),
        }))
    }
    fn skip_cache(&self) -> Query {
        Query(Arc::new(Self {
            query: self.query.clone().skip_cache(),
            render: self.render.clone(),
            convert: self.convert.clone(),
        }))
    }
}

#[derive(Clone)]
pub struct Sorted {
    query: Query,
    by: By,
}
impl Sorted {
    pub(crate) fn on_relays(&self, relays: Vec<RelayUrl>) -> Self {
        Self {
            query: self.query.on_relays(relays),
            by: self.by,
        }
    }
    pub(crate) fn only_on_relays(&self, relays: Vec<RelayUrl>) -> Self {
        Self {
            query: self.query.only_on_relays(relays),
            by: self.by,
        }
    }
    pub(crate) fn use_relays(&self, use_relays: bool) -> Self {
        Self {
            query: self.query.use_relays(use_relays),
            by: self.by,
        }
    }
    pub(crate) fn with_session(&self, session: Session) -> Self {
        Self {
            query: self.query.with_session(session),
            by: self.by,
        }
    }
    pub(crate) fn skip_cache(&self) -> Self {
        Self {
            query: self.query.skip_cache(),
            by: self.by,
        }
    }
    pub(crate) fn start(&self) -> Started {
        self.query.0.start(Some(self.by))
    }
}

#[derive(Clone)]
pub struct Latest(Arc<dyn LatestDescription>);

trait LatestDescription: Send + Sync {
    fn on_relays(&self, relays: Vec<RelayUrl>) -> Latest;
    fn only_on_relays(&self, relays: Vec<RelayUrl>) -> Latest;
    fn use_relays(&self, use_relays: bool) -> Latest;
    fn with_session(&self, session: Session) -> Latest;
    fn skip_cache(&self) -> Latest;
    fn close_on_eose(&self) -> Latest;
    fn accepted_staleness(&self, staleness: Duration) -> Latest;
    fn without_accepted_staleness(&self) -> Latest;
    fn groupable(&self, groupable: bool) -> Latest;
    fn start(&self) -> StartedLatest;
}

type BuildLatestView<T> = Arc<dyn Fn(Live<Option<T>>) -> LiveView + Send + Sync>;

struct TypedLatest<T> {
    query: LatestQuery<T>,
    build_view: BuildLatestView<T>,
}

impl Latest {
    pub(crate) fn new<T: Send + Sync + 'static>(
        query: LatestQuery<T>,
        build_view: impl Fn(Live<Option<T>>) -> LiveView + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(TypedLatest {
            query,
            build_view: Arc::new(build_view),
        }))
    }
    pub(crate) fn on_relays(&self, relays: Vec<RelayUrl>) -> Self {
        self.0.on_relays(relays)
    }
    pub(crate) fn only_on_relays(&self, relays: Vec<RelayUrl>) -> Self {
        self.0.only_on_relays(relays)
    }
    pub(crate) fn use_relays(&self, use_relays: bool) -> Self {
        self.0.use_relays(use_relays)
    }
    pub(crate) fn with_session(&self, session: Session) -> Self {
        self.0.with_session(session)
    }
    pub(crate) fn skip_cache(&self) -> Self {
        self.0.skip_cache()
    }
    pub(crate) fn close_on_eose(&self) -> Self {
        self.0.close_on_eose()
    }
    pub(crate) fn accepted_staleness(&self, staleness: Duration) -> Self {
        self.0.accepted_staleness(staleness)
    }
    pub(crate) fn without_accepted_staleness(&self) -> Self {
        self.0.without_accepted_staleness()
    }
    pub(crate) fn groupable(&self, groupable: bool) -> Self {
        self.0.groupable(groupable)
    }
    pub(crate) fn start(&self) -> StartedLatest {
        self.0.start()
    }
}

impl<T: Send + Sync + 'static> LatestDescription for TypedLatest<T> {
    fn on_relays(&self, relays: Vec<RelayUrl>) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().on_relays(relays),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn only_on_relays(&self, relays: Vec<RelayUrl>) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().only_on_relays(relays),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn use_relays(&self, use_relays: bool) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().use_relays(use_relays),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn with_session(&self, session: Session) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().with_session(session),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn skip_cache(&self) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().skip_cache(),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn close_on_eose(&self) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().close_on_eose(),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn accepted_staleness(&self, staleness: Duration) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().accepted_staleness(staleness),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn without_accepted_staleness(&self) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().without_accepted_staleness(),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn groupable(&self, groupable: bool) -> Latest {
        Latest(Arc::new(Self {
            query: self.query.clone().groupable(groupable),
            build_view: Arc::clone(&self.build_view),
        }))
    }
    fn start(&self) -> StartedLatest {
        let started = self.query.clone().start();
        let view = (self.build_view)(started.live());
        StartedLatest(Arc::new(TypedStartedLatest { started, view }))
    }
}

#[derive(Clone)]
pub struct StartedLatest(Arc<dyn RunningLatest>);

trait RunningLatest: Send + Sync {
    fn view(&self) -> LiveView;
    fn requests(&self) -> Live<Arc<[RelayRequest]>>;
    fn backfill(&self) -> Live<Backfill>;
    fn close(&self);
    fn stop(&self);
}

struct TypedStartedLatest<T: Send + Sync + 'static> {
    started: LatestSubscription<T>,
    view: LiveView,
}

impl<T: Send + Sync + 'static> RunningLatest for TypedStartedLatest<T> {
    fn view(&self) -> LiveView {
        self.view.clone()
    }
    fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.started.requests()
    }
    fn backfill(&self) -> Live<Backfill> {
        self.started.backfill()
    }
    fn close(&self) {
        self.started.close();
    }
    fn stop(&self) {
        self.started.stop();
    }
}

impl StartedLatest {
    pub(crate) fn view(&self) -> LiveView {
        self.0.view()
    }
    pub(crate) fn changes(&self) -> Vec<Changes> {
        self.view().changes()
    }
    pub(crate) fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.0.requests()
    }
    pub(crate) fn backfill(&self) -> Live<Backfill> {
        self.0.backfill()
    }
    pub(crate) fn close(&self) {
        self.0.close();
    }
    pub(crate) fn stop(&self) {
        self.0.stop();
    }
}

#[derive(Clone)]
pub struct Started(Arc<dyn Running>);
trait Running: Send + Sync {
    fn view(&self) -> LiveView;
    fn set_view(&self) -> LiveView;
    fn requests(&self) -> Live<Arc<[RelayRequest]>>;
    fn close(&self);
    fn stop(&self);
    fn sorted(&self) -> bool;
}
struct TypedStarted<T: Ord + Clone + Send + Sync + 'static, C: Send + Sync + 'static> {
    started: ValueSubscription<T, C>,
    view: LiveView,
    set: LiveView,
    sorted: bool,
}
impl<T: Ord + Clone + Send + Sync + 'static, C: Send + Sync + 'static> Running
    for TypedStarted<T, C>
{
    fn view(&self) -> LiveView {
        self.view.clone()
    }
    fn set_view(&self) -> LiveView {
        self.set.clone()
    }
    fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.started.requests()
    }
    fn close(&self) {
        self.started.close();
    }
    fn stop(&self) {
        self.started.stop();
    }
    fn sorted(&self) -> bool {
        self.sorted
    }
}
impl Started {
    pub(crate) fn view(&self) -> LiveView {
        self.0.view()
    }
    pub(crate) fn set_view(&self) -> LiveView {
        self.0.set_view()
    }
    pub(crate) fn changes(&self) -> Vec<Changes> {
        self.view().changes()
    }
    pub(crate) fn entries(&self) -> Vec<(String, Option<usize>)> {
        let Value::List(rows) = self.view().read() else {
            return Vec::new();
        };
        rows.iter()
            .map(|value| {
                if self.0.sorted() {
                    let item = value.field("value").ok();
                    let label = item
                        .as_ref()
                        .map_or_else(|| display_value(value), display_value);
                    let count = value
                        .field("events")
                        .ok()
                        .and_then(|count| count.to_json().as_u64())
                        .map(|count| count as usize);
                    (label, count)
                } else {
                    (display_value(value), None)
                }
            })
            .collect()
    }
    pub(crate) fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.0.requests()
    }
    pub(crate) fn close(&self) {
        self.0.close();
    }
    pub(crate) fn stop(&self) {
        self.0.stop();
    }
    pub(crate) fn downgrade(&self) -> WeakStarted {
        WeakStarted(Arc::downgrade(&self.0))
    }
}
pub(crate) struct WeakStarted(Weak<dyn Running>);
impl WeakStarted {
    pub(crate) fn upgrade(&self) -> Option<Started> {
        self.0.upgrade().map(Started)
    }
}
fn display_value(value: &Value) -> String {
    if let Value::Native(Native::App(object)) = value
        && let Some(line) = object.summary_line()
    {
        return line;
    }
    let json = value.to_json();
    json.as_str()
        .map_or_else(|| json.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::AppObject;

    struct Summarized(String);

    impl AppObject for Summarized {
        fn type_name(&self) -> &'static str {
            "Summarized"
        }

        fn render(&self) -> serde_json::Value {
            serde_json::json!({ "raw": self.0 })
        }

        fn summary_line(&self) -> Option<String> {
            Some(format!("summary: {}", self.0))
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    #[tokio::test]
    async fn erased_queries_preserve_typed_values_and_weak_widget_ownership() {
        let query = Query::new(
            LiveQuery::<(String, u16)>::empty(),
            |(name, kind)| Value::from_json(serde_json::json!({"name": name, "kind": kind})),
            |_| Err("expected a typed row".to_owned()),
        );
        assert!(query.get::<(String, u16)>().is_some());
        assert!(query.get::<String>().is_none());
        assert!(query.union(&Query::texts(LiveQuery::empty())).is_err());

        // Relay/session/cache settings preserve typed identity.
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let configured = query
            .on_relays(vec![relay.clone()])
            .only_on_relays(vec![relay])
            .use_relays(false)
            .with_session(Session::from(PublicKey::from_byte_array([1; 32])))
            .skip_cache();
        assert!(configured.get::<(String, u16)>().is_some());

        let started = configured.union(&query).unwrap().sorted(By::Newest).start();
        let weak = started.downgrade();
        let live = started.set_view();
        assert!(
            live.live::<std::collections::BTreeSet<(String, u16)>>()
                .is_some()
        );
        assert!(weak.upgrade().is_some());
        drop(started);
        assert!(weak.upgrade().is_none());
        assert_eq!(live.read().to_json(), serde_json::json!([]));
    }

    #[test]
    fn display_value_prefers_app_object_summary_line() {
        let value = Value::Native(Native::App(Arc::new(Summarized("demo".to_owned()))));
        assert_eq!(display_value(&value), "summary: demo");
    }
}
