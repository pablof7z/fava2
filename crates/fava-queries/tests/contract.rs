use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use fava_events::{EventRecord, RelayUrl};
use fava_live::Value;
use fava_queries::{
    Evaluation, EvaluationEnvironment, EventRequest, EventSource, InitialResponse,
    InitialResponseOutcome, Query, QueryResult, QueryValue, RelayDocument, SourceFailure,
    SourceInterruption, SourceKind, SourceRecord, ValueAssociation,
};
use nostr::prelude::{Event, EventBuilder, Filter, FinalizeEvent, Keys, Kind, PublicKey};

#[derive(Default)]
struct Empty;

impl EvaluationEnvironment for Empty {
    fn events(&self, request: &EventRequest) -> Evaluation<Event> {
        let failure = request
            .filters()
            .iter()
            .any(|filter| filter.search.is_some())
            .then_some(SourceFailure::UnsupportedNativeConstraint { field: "search" });
        Evaluation {
            values: Vec::new(),
            sources: vec![SourceRecord::new(
                request.query(),
                0,
                SourceKind::Store,
                InitialResponse::NotApplicable,
                None,
                failure,
                false,
            )],
            inputs: Vec::new(),
        }
    }

    fn document(
        &self,
        input: fava_queries::QueryId,
        relay: &RelayUrl,
    ) -> Evaluation<RelayDocument> {
        Evaluation {
            values: vec![QueryValue::document(
                RelayDocument::new(relay.clone(), serde_json::json!({}), None),
                input,
                relay.clone(),
            )],
            sources: vec![SourceRecord::new(
                input,
                0,
                SourceKind::Document {
                    relay: relay.clone(),
                },
                InitialResponse::NotApplicable,
                None,
                None,
                false,
            )],
            inputs: Vec::new(),
        }
    }
}

fn key() -> PublicKey {
    Keys::generate().public_key()
}

#[test]
fn construction_is_inert_clone_stable_and_structural_for_event_leaves() {
    let relay: RelayUrl = "wss://relay.example".parse().unwrap();
    let live = Value::new(Some(key()));
    let selected = Query::live(live.live()).filter_map(|key| *key);
    let query = Query::only_from([Filter::new().kind(Kind::TextNote)], [relay])
        .authors([Query::fixed(key()), selected]);
    let cloned = query.clone();
    let equivalent = Query::only_from(
        query.filters().unwrap().iter().cloned(),
        match query.source().unwrap() {
            EventSource::OnlyFrom(relays) => relays.clone(),
            _ => unreachable!(),
        },
    )
    .authors([]);

    assert_eq!(query.id(), cloned.id());
    assert_ne!(query.id(), equivalent.id());
    assert!(query.evaluate(&Empty).values.is_empty());
}

#[test]
fn empty_dynamic_author_branch_never_opens_an_unrestricted_read() {
    let missing = Query::fixed(None::<PublicKey>).filter_map(|key| *key);
    let query = Query::events([Filter::new().kind(Kind::TextNote)]).authors([missing]);
    let evaluated = query.evaluate(&Empty);
    assert!(evaluated.values.is_empty());
    assert!(
        evaluated
            .sources
            .iter()
            .all(|source| source.failure().is_none())
    );
}

struct NonClone(u8);

#[test]
fn typed_callbacks_allow_zero_many_and_non_clone_non_comparable_values() {
    let callback =
        Query::fixed(2_u8).flat_map(|value| (0..*value).map(NonClone).collect::<Vec<_>>());
    let clone = callback.clone();
    let independent =
        Query::fixed(2_u8).flat_map(|value| (0..*value).map(NonClone).collect::<Vec<_>>());
    let values = callback.evaluate(&Empty).values;
    assert_eq!(
        values
            .iter()
            .map(|value| value.value().0)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(callback.id(), clone.id());
    assert_ne!(callback.id(), independent.id());
}

#[test]
fn native_search_and_extensions_are_preserved_without_claiming_support() {
    let mut filter = Filter::new().search("term");
    filter.generic_tags.insert(
        nostr::prelude::SingleLetterTag::from_char('x').unwrap(),
        BTreeSet::from(["extension".into()]),
    );
    let query = Query::events([filter.clone()]);
    assert_eq!(query.filters().unwrap(), [filter]);
    assert!(matches!(
        query.evaluate(&Empty).sources[0].failure(),
        Some(SourceFailure::UnsupportedNativeConstraint { field: "search" })
    ));
}

#[test]
fn result_records_keep_associations_and_independent_history_facts() {
    let event = EventBuilder::new(Kind::TextNote, "accepted")
        .finalize(&Keys::generate())
        .unwrap();
    let input = Query::fixed(1_u8).id();
    let source = SourceRecord::new(
        input,
        3,
        SourceKind::Relay {
            relay: "wss://relay.example".parse().unwrap(),
        },
        InitialResponse::Processed {
            provider: 7,
            filters: vec![Filter::new()].into(),
            attempt: 3,
            accepted_events: 1,
            invalid_events: 0,
            outcome: InitialResponseOutcome::Succeeded,
        },
        Some(SourceInterruption {
            attempt: 4,
            reason: "disconnected".into(),
        }),
        None,
        false,
    );
    assert!(matches!(
        source.initial_response(),
        InitialResponse::Processed { .. }
    ));
    assert_eq!(source.interruption().unwrap().attempt, 4);

    // EventRecord construction remains owned by Events; association access is
    // compile-checked here without fabricating a record.
    let _: Option<&EventRecord> = ValueAssociation::Fixed { input }.accepted_record();
    let fixed = Query::fixed(event).evaluate(&Empty);
    assert!(matches!(
        fixed.values[0].associations()[0],
        ValueAssociation::Fixed { .. }
    ));
    let shared = Arc::clone(&fixed.values[0].value_arc());
    assert_eq!(shared.kind, Kind::TextNote);
}

#[derive(Default)]
struct Recording {
    requests: RefCell<Vec<EventRequest>>,
}

impl EvaluationEnvironment for Recording {
    fn events(&self, request: &EventRequest) -> Evaluation<Event> {
        self.requests.borrow_mut().push(request.clone());
        Evaluation::default()
    }

    fn document(
        &self,
        input: fava_queries::QueryId,
        relay: &RelayUrl,
    ) -> Evaluation<RelayDocument> {
        Empty.document(input, relay)
    }
}

#[test]
fn author_union_deduplicates_and_nested_leaves_keep_independent_sources() {
    let author = key();
    let relay_a: RelayUrl = "wss://a.example".parse().unwrap();
    let relay_b: RelayUrl = "wss://b.example".parse().unwrap();
    let authored = Query::only_from([Filter::new().kind(Kind::TextNote)], [relay_a.clone()])
        .authors([Query::fixed(author), Query::fixed(author)]);
    let nested = Query::fixed(())
        .query_map(move |_| Query::from([Filter::new().kind(Kind::Metadata)], [relay_b.clone()]));
    let query = Query::union([authored, nested]);
    let environment = Recording::default();
    query.evaluate(&environment);
    let requests = environment.requests.borrow();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].filters()[0].authors.as_ref().unwrap().len(), 1);
    assert!(
        matches!(requests[0].source(), EventSource::OnlyFrom(relays) if relays.contains(&relay_a))
    );
    assert!(
        matches!(requests[1].source(), EventSource::From(relays) if relays.contains(&"wss://b.example".parse().unwrap()))
    );
}

#[test]
fn live_updates_preserve_description_identity_and_documents_keep_associations() {
    let value = Value::new(1_u8);
    let query = Query::live(value.live());
    let id = query.id();
    value.set(2).unwrap();
    assert_eq!(query.id(), id);
    let evaluated = query.evaluate(&Empty);
    assert_eq!(*evaluated.values[0].value(), 2);

    let relay: RelayUrl = "wss://document.example".parse().unwrap();
    let document = Query::relay_document(relay.clone()).evaluate(&Empty);
    assert!(matches!(
        document.values[0].associations()[0],
        ValueAssociation::Document { .. }
    ));
    assert!(matches!(
        document.sources[0].kind(),
        SourceKind::Document { relay: source } if source == &relay
    ));
}

#[test]
fn erasure_preserves_query_identity_and_result_facts() {
    let query = Query::fixed(7_u8);
    let erased = query.clone().erase();
    assert_eq!(erased.id(), query.id());

    let evaluated = erased.evaluate(&Empty);
    let restored = QueryResult::new(evaluated.values, evaluated.sources)
        .downcast::<u8>()
        .unwrap();
    assert_eq!(*restored.values()[0].value(), 7);
    assert_eq!(restored.sources()[0].input(), query.id());
    assert!(matches!(
        restored.values()[0].associations()[0],
        ValueAssociation::Fixed { input } if input == query.id()
    ));
}
