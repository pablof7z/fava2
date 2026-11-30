//! `fava_napplets`: read-only NIP-5D napplet manifest decoding, live resolution, composable
//! discovery/lineage queries, NAP-INTENT helpers, and colored terminal widgets/cards.

mod manifest_card;

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use fava_napplets::{
    FavaNapplets, KIND_NAPPLET_NAMED, KIND_NAPPLET_ROOT, KIND_NAPPLET_SNAPSHOT, NappletConvention,
    NappletFilterExt, NappletKind, NappletManifest, NappletRef, lineage_of_filter, manifest_filter,
    napplets_filter, snapshots_of_filter,
};
use fava_nip19::{Nip19, decode as decode_nip19};
use fava_primitives::{Coordinate, RelayUrl};
use fava_relay::ReqState;
use serde_json::json;

use super::{native, objects::app, params, presentation, this};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::Query;
use crate::value::{AppObject, Native, Value};
use manifest_card::{
    LiveNappletCard, NappletManifestCard, NappletWidgetObject, manifest_summary_line, napplet_card,
    napplet_check_card, napplet_list_card, pending_napplet_card, read_manifests,
};

const AWAIT_TIMEOUT: Duration = Duration::from_secs(5);

pub fn fava_napplets() -> Module {
    Module::new("fava_napplets")
        .with_extension(fava_extension())
        .with_extension(filter_extension())
        .function(napplets_filter_function())
        .function(manifest_filter_function())
        .function(snapshots_of_filter_function())
        .function(lineage_of_filter_function())
        .function(parse_napplet_target_function())
        .function(parse_capabilities_function())
        .function(format_capabilities_function())
        .function(latest_napplet_function())
        .function(await_napplet_function())
        .function(await_napplets_function())
        .function(napplet_card_function())
        .function(napplet_check_card_function())
        .function(napplet_list_card_function())
        .with_type(napplet_kind_type())
        .with_type(napplet_ref_type())
        .with_type(napplet_convention_type())
        .with_type(napplet_manifest_type())
        .with_type(napplet_widget_type())
}

fn fava_extension() -> TypeBinding {
    TypeBinding::new(
        "Fava",
        vec![
            Function::sync(
                "napplet",
                Some(Receiver::Ref),
                params![("reference", "&NappletRef")],
                "fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest>",
                "Live query resolving one NIP-5D manifest reference. Chain `.on_relays(hints)` or `.only_on_relays(...)` then `.start()`.",
                |call| {
                    let reference = &call.app_arg::<NappletRefObject>(0, "NappletRef")?.0;
                    Ok(manifest_query(this!(call, Fava).napplet(reference)))
                },
            ),
            Function::sync(
                "napplets",
                Some(Receiver::Ref),
                params![("filter", "Filter")],
                "fn napplets(&self, filter: Filter) -> LiveQuery<NappletManifest>",
                "Live query decoding all valid NIP-5D manifests matching `filter` (compose with `napplets_filter()`, `manifest_filter()`, and `NappletFilterExt`).",
                |call| {
                    let filter = call.convert(0, convert_filter)?;
                    Ok(manifest_query(this!(call, Fava).napplets(filter)))
                },
            ),
            Function::sync(
                "napplets_by",
                Some(Receiver::Ref),
                params![("authors", "impl Values<PublicKey>")],
                "fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest>",
                "Live query resolving living NIP-5D manifests (15129 and 35129) published by `authors` (a key, list, Live, or LiveQuery such as `$fava.follows($me)`).",
                |call| {
                    let fava = this!(call, Fava);
                    let authors =
                        call.convert(0, |value| convert::values(value, convert::public_key))?;
                    Ok(manifest_query(
                        authors.apply(|parts| fava.napplets_by(parts)),
                    ))
                },
            ),
            Function::sync(
                "napplet_snapshots",
                Some(Receiver::Ref),
                params![("parent", "Coordinate")],
                "fn napplet_snapshots(&self, parent: Coordinate) -> LiveQuery<NappletManifest>",
                "Live query resolving 5129 pinned snapshots whose immediate parent (`a` tag) is `parent`.",
                |call| {
                    let parent = call.convert(0, convert_coordinate)?;
                    Ok(manifest_query(this!(call, Fava).napplet_snapshots(parent)))
                },
            ),
            Function::sync(
                "napplet_lineage",
                Some(Receiver::Ref),
                params![("root", "Coordinate")],
                "fn napplet_lineage(&self, root: Coordinate) -> LiveQuery<NappletManifest>",
                "Live query resolving 5129 pinned snapshots whose root lineage (`A` tag) is `root`.",
                |call| {
                    let root = call.convert(0, convert_coordinate)?;
                    Ok(manifest_query(this!(call, Fava).napplet_lineage(root)))
                },
            ),
        ],
    )
}

fn filter_extension() -> TypeBinding {
    TypeBinding::new(
        "Filter",
        vec![
            Function::sync(
                "archetypes",
                Some(Receiver::Ref),
                params![("archetypes", "impl Values<String>")],
                "fn archetypes(&self, archetypes: impl Values<String>) -> Filter",
                "Requires a `z` archetype tag matching one of `archetypes`.",
                |call| {
                    let values = call.convert(0, |value| convert::values(value, convert::text))?;
                    let filter = this!(call, Filter);
                    Ok(native!(
                        Filter,
                        values.apply(|parts| filter.archetypes(parts))
                    ))
                },
            ),
            Function::sync(
                "intents",
                Some(Receiver::Ref),
                params![("conventions", "impl Values<String>")],
                "fn intents(&self, conventions: impl Values<String>) -> Filter",
                "Requires an `i` intent convention tag matching one of `conventions`.",
                |call| {
                    let values = call.convert(0, |value| convert::values(value, convert::text))?;
                    let filter = this!(call, Filter);
                    Ok(native!(Filter, values.apply(|parts| filter.intents(parts))))
                },
            ),
            Function::sync(
                "required_capabilities",
                Some(Receiver::Ref),
                params![("domains", "impl Values<String>")],
                "fn required_capabilities(&self, domains: impl Values<String>) -> Filter",
                "Requires an `R` required-capability tag matching one of `domains`.",
                |call| {
                    let values = call.convert(0, |value| convert::values(value, convert::text))?;
                    let filter = this!(call, Filter);
                    Ok(native!(
                        Filter,
                        values.apply(|parts| filter.required_capabilities(parts))
                    ))
                },
            ),
            Function::sync(
                "optional_capabilities",
                Some(Receiver::Ref),
                params![("domains", "impl Values<String>")],
                "fn optional_capabilities(&self, domains: impl Values<String>) -> Filter",
                "Requires an `O` optional-capability tag matching one of `domains`.",
                |call| {
                    let values = call.convert(0, |value| convert::values(value, convert::text))?;
                    let filter = this!(call, Filter);
                    Ok(native!(
                        Filter,
                        values.apply(|parts| filter.optional_capabilities(parts))
                    ))
                },
            ),
        ],
    )
}

fn napplets_filter_function() -> Function {
    Function::sync(
        "napplets_filter",
        None,
        params![],
        "pub fn napplets_filter() -> Filter",
        "A Filter matching living NIP-5D napplet kinds (15129 roots and 35129 named apps).",
        |_| Ok(native!(Filter, napplets_filter())),
    )
}

fn manifest_filter_function() -> Function {
    Function::sync(
        "manifest_filter",
        None,
        params![],
        "pub fn manifest_filter() -> Filter",
        "A Filter matching all three NIP-5D manifest kinds (5129, 15129, and 35129).",
        |_| Ok(native!(Filter, manifest_filter())),
    )
}

fn snapshots_of_filter_function() -> Function {
    Function::sync(
        "snapshots_of_filter",
        None,
        params![("parents", "impl Values<Coordinate>")],
        "pub fn snapshots_of_filter(parents: impl Values<Coordinate>) -> Filter",
        "A Filter matching 5129 snapshots whose immediate parent (`a` tag) is in `parents`.",
        |call| {
            let parents = call.convert(0, |value| convert::values(value, convert_coordinate))?;
            Ok(native!(Filter, parents.apply(snapshots_of_filter)))
        },
    )
}

fn lineage_of_filter_function() -> Function {
    Function::sync(
        "lineage_of_filter",
        None,
        params![("roots", "impl IntoIterator<Item = Coordinate>")],
        "pub fn lineage_of_filter(roots: impl IntoIterator<Item = Coordinate>) -> Filter",
        "A Filter matching 5129 snapshots whose root lineage (`A` tag) is in `roots`.",
        |call| {
            let roots = call.convert(0, |value| match value {
                Value::List(_) => convert::list(value, convert_coordinate),
                other => convert_coordinate(other).map(|coord| vec![coord]),
            })?;
            Ok(native!(Filter, lineage_of_filter(roots)))
        },
    )
}

fn parse_napplet_target_function() -> Function {
    Function::sync(
        "parse_napplet_target",
        None,
        params![("text", "&str")],
        "REPL only: fn parse_napplet_target(text: &str) -> Result<Object, Error>",
        "Decodes a user-facing NIP-19 link (naddr1, nevent1, note1, npub1, nprofile1) or coordinate (`15129:<hex>:`, `35129:<hex>:<d>`) into `{ reference, relays, kind }`.",
        |call| {
            let text = call.convert(0, convert::text)?;
            parse_napplet_target(&text)
                .map(|parsed| {
                    Value::Object(
                        [
                            (
                                "reference".to_owned(),
                                app(NappletRefObject(parsed.reference)),
                            ),
                            (
                                "relays".to_owned(),
                                Value::List(parsed.relays.into_iter().map(Value::Text).collect()),
                            ),
                            (
                                "kind".to_owned(),
                                Value::Text(kind_name(parsed.kind).to_owned()),
                            ),
                        ]
                        .into(),
                    )
                })
                .map_err(Failure::Repl)
        },
    )
}

fn parse_capabilities_function() -> Function {
    Function::sync(
        "parse_capabilities",
        None,
        params![("text", "&str")],
        "REPL only: fn parse_capabilities(text: &str) -> Vec<String>",
        "Splits a comma-separated capability list (`\"relay,signer,theme\"`; `\"none\"` or empty gives `[]`).",
        |call| {
            let text = call.convert(0, convert::text)?;
            Ok(Value::List(
                parse_capabilities(&text)
                    .into_iter()
                    .map(Value::Text)
                    .collect(),
            ))
        },
    )
}

fn format_capabilities_function() -> Function {
    Function::sync(
        "format_capabilities",
        None,
        params![("capabilities", "Vec<String>")],
        "REPL only: fn format_capabilities(capabilities: Vec<String>) -> String",
        "Formats a capability list as a human-readable comma-separated string (`\"none\"` when empty).",
        |call| {
            let caps = call.convert(0, |value| convert::list(value, convert::text))?;
            let formatted = if caps.is_empty() {
                "none".to_owned()
            } else {
                caps.join(", ")
            };
            Ok(Value::Text(formatted))
        },
    )
}

fn latest_napplet_function() -> Function {
    Function::sync(
        "latest_napplet",
        None,
        params![("started", "&ValueSubscription<NappletManifest>")],
        "REPL only: fn latest_napplet(started: &ValueSubscription<NappletManifest>) -> Option<NappletManifest>",
        "Returns the newest live NappletManifest currently held by an existing manifest subscription, or `null` if none has arrived yet.",
        |call| {
            let started = manifest_subscription_arg(&call, 0)?;
            let mut manifests = read_manifests(&started);
            manifests.sort_by(|a, b| {
                b.created_at
                    .cmp(&a.created_at)
                    .then_with(|| a.id.cmp(&b.id))
            });
            Ok(manifests
                .into_iter()
                .next()
                .map_or(Value::Null, |m| app(NappletManifestObject(m))))
        },
    )
}

fn await_napplet_function() -> Function {
    Function::asynchronous(
        "await_napplet",
        None,
        params![("started", "&ValueSubscription<NappletManifest>")],
        "REPL only: async fn await_napplet(started: &ValueSubscription<NappletManifest>) -> Option<NappletManifest>",
        "Waits on an existing manifest subscription until one manifest arrives, every relay reaches EOSE/Closed, or 5 seconds elapse.",
        |call| async move {
            let started = manifest_subscription_arg(&call, 0)?;
            let manifest = await_first_manifest(&started).await;
            Ok(manifest.map_or(Value::Null, |m| app(NappletManifestObject(m))))
        },
    )
}

fn await_napplets_function() -> Function {
    Function::asynchronous(
        "await_napplets",
        None,
        params![("started", "&ValueSubscription<NappletManifest>")],
        "REPL only: async fn await_napplets(started: &ValueSubscription<NappletManifest>) -> Vec<NappletManifest>",
        "Waits on an existing manifest catalog subscription until every relay reaches EOSE/Closed (or 5 seconds elapse) and returns the discovered manifests.",
        |call| async move {
            let started = manifest_subscription_arg(&call, 0)?;
            let manifests = await_catalog_eose(&started).await;
            Ok(Value::List(
                manifests
                    .into_iter()
                    .map(|m| app(NappletManifestObject(m)))
                    .collect(),
            ))
        },
    )
}

fn napplet_card_function() -> Function {
    Function::sync(
        "napplet_card",
        None,
        params![("manifest", "&Value")],
        "REPL only: fn napplet_card(manifest: &Value) -> PresentationWidget",
        "Formats one NappletManifest (or `null` when none arrived yet) as a colored presentation card with all NIP-5D fields.",
        |call| match call.arg(0) {
            Value::Null => Ok(presentation::snapshot(pending_napplet_card())),
            other => {
                let manifest =
                    &convert::app_object::<NappletManifestObject>(other, "NappletManifest")
                        .map_err(Failure::repl)?
                        .0;
                Ok(presentation::snapshot(napplet_card(manifest)))
            }
        },
    )
}

fn napplet_check_card_function() -> Function {
    Function::sync(
        "napplet_check_card",
        None,
        params![
            ("manifest", "&NappletManifest"),
            ("available", "Vec<String>")
        ],
        "REPL only: fn napplet_check_card(manifest: &NappletManifest, available: Vec<String>) -> PresentationWidget",
        "Formats a colored shell capability compatibility check for `manifest` against `available` NAP domains.",
        |call| {
            let manifest = &call
                .app_arg::<NappletManifestObject>(0, "NappletManifest")?
                .0;
            let available = call.convert(1, |value| convert::list(value, convert::text))?;
            Ok(presentation::snapshot(napplet_check_card(
                manifest, &available,
            )))
        },
    )
}

fn napplet_list_card_function() -> Function {
    Function::sync(
        "napplet_list_card",
        None,
        params![
            ("title", "&str"),
            ("manifests", "&Value"),
            ("available", "Option<Vec<String>>")
        ],
        "REPL only: fn napplet_list_card(title: &str, manifests: &Value, available: Option<Vec<String>>) -> PresentationWidget",
        "Formats a Vec<NappletManifest> or started ValueSubscription<NappletManifest> as a colored catalog card; pass `null` for `available` to omit compatibility badges.",
        |call| {
            let title = call.convert(0, convert::text)?;
            let manifests = extract_manifest_list(call.arg(1))?;
            let available = call.convert(2, |value| {
                convert::optional(value, |v| convert::list(v, convert::text))
            })?;
            Ok(presentation::snapshot(napplet_list_card(
                &title,
                &manifests,
                available.as_deref(),
            )))
        },
    )
}

fn napplet_kind_type() -> TypeBinding {
    TypeBinding::new(
        "NappletKind",
        vec![
            Function::unit(
                "Snapshot",
                "NappletKind::Snapshot",
                "Pinned snapshot manifest kind (5129).",
                app(NappletKindObject(NappletKind::Snapshot)),
            ),
            Function::unit(
                "Root",
                "NappletKind::Root",
                "Replaceable author root manifest kind (15129).",
                app(NappletKindObject(NappletKind::Root)),
            ),
            Function::unit(
                "Named",
                "NappletKind::Named",
                "Addressable publisher-scoped named manifest kind (35129).",
                app(NappletKindObject(NappletKind::Named)),
            ),
            Function::sync(
                "try_from",
                None,
                params![("kind", "u16")],
                "fn try_from(kind: u16) -> Result<NappletKind, ParseError>",
                "Parses a numeric Nostr kind (5129, 15129, or 35129) into a NappletKind.",
                |call| {
                    let kind = call.convert(0, convert::kind)?;
                    NappletKind::try_from(kind)
                        .map(|k| app(NappletKindObject(k)))
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
            Function::sync(
                "as_u16",
                Some(Receiver::Ref),
                params![],
                "pub const fn as_u16(&self) -> u16",
                "The numeric Nostr event kind (5129, 15129, or 35129).",
                |call| {
                    let kind = call.app::<NappletKindObject>()?.0;
                    Ok(Value::Number(kind.as_u16().into()))
                },
            ),
        ],
    )
}

fn napplet_ref_type() -> TypeBinding {
    TypeBinding::new(
        "NappletRef",
        vec![
            Function::sync(
                "snapshot",
                None,
                params![("id", "EventId")],
                "pub const fn snapshot(id: EventId) -> NappletRef",
                "References a pinned snapshot manifest (kind 5129) by EventId (hex, note1, or nevent1).",
                |call| {
                    let id = call.event_id(0)?;
                    Ok(app(NappletRefObject(NappletRef::snapshot(id))))
                },
            ),
            Function::sync(
                "root",
                None,
                params![("author", "PublicKey")],
                "pub const fn root(author: PublicKey) -> NappletRef",
                "References an author's replaceable root manifest (kind 15129).",
                |call| {
                    let author = call.public_key(0)?;
                    Ok(app(NappletRefObject(NappletRef::root(author))))
                },
            ),
            Function::sync(
                "named",
                None,
                params![("author", "PublicKey"), ("identifier", "impl Into<String>")],
                "pub fn named(author: PublicKey, identifier: impl Into<String>) -> Result<NappletRef, ParseError>",
                "References a publisher-scoped named manifest (kind 35129); rejects an empty `identifier`.",
                |call| {
                    let author = call.public_key(0)?;
                    let identifier = call.convert(1, convert::text)?;
                    NappletRef::named(author, identifier)
                        .map(|reference| app(NappletRefObject(reference)))
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
            Function::sync(
                "try_from",
                None,
                params![("coordinate", "Coordinate")],
                "fn try_from(coordinate: Coordinate) -> Result<NappletRef, ParseError>",
                "Converts a `15129:<pubkey>:` or `35129:<pubkey>:<d>` coordinate into a NappletRef.",
                |call| {
                    let coordinate = call.convert(0, convert_coordinate)?;
                    NappletRef::try_from(coordinate)
                        .map(|reference| app(NappletRefObject(reference)))
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
            Function::sync(
                "kind",
                Some(Receiver::Ref),
                params![],
                "pub const fn kind(&self) -> NappletKind",
                "The manifest kind this reference addresses.",
                |call| {
                    let reference = &call.app::<NappletRefObject>()?.0;
                    Ok(app(NappletKindObject(reference.kind())))
                },
            ),
            Function::sync(
                "filter",
                Some(Receiver::Ref),
                params![],
                "pub fn filter(&self) -> Filter",
                "A `fava` Filter matching the manifest event for this reference.",
                |call| {
                    let reference = &call.app::<NappletRefObject>()?.0;
                    Ok(native!(Filter, reference.filter()))
                },
            ),
        ],
    )
}

fn napplet_convention_type() -> TypeBinding {
    TypeBinding::new(
        "NappletConvention",
        vec![
            Function::sync(
                "new",
                None,
                params![
                    ("archetype", "impl Into<String>"),
                    ("action", "impl Into<String>")
                ],
                "pub fn new(archetype: impl Into<String>, action: impl Into<String>) -> Result<NappletConvention, ParseError>",
                "Constructs a NAP-INTENT convention from non-empty `archetype` and `action` segments.",
                |call| {
                    let archetype = call.convert(0, convert::text)?;
                    let action = call.convert(1, convert::text)?;
                    NappletConvention::new(archetype, action)
                        .map(|conv| app(NappletConventionObject(conv)))
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
            Function::sync(
                "parse",
                None,
                params![("identity", "&str")],
                "pub fn parse(identity: &str) -> Result<NappletConvention, ParseError>",
                "Parses a queryless, fragment-free `napplet:<archetype>/<action>` convention identity.",
                |call| {
                    let identity = call.convert(0, convert::text)?;
                    NappletConvention::parse(&identity)
                        .map(|conv| app(NappletConventionObject(conv)))
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
            Function::sync(
                "as_identity",
                Some(Receiver::Ref),
                params![],
                "pub fn as_identity(&self) -> String",
                "Formats this convention as `napplet:<archetype>/<action>`.",
                |call| {
                    let conv = &call.app::<NappletConventionObject>()?.0;
                    Ok(Value::Text(conv.as_identity()))
                },
            ),
        ],
    )
}

fn napplet_manifest_type() -> TypeBinding {
    TypeBinding::new(
        "NappletManifest",
        vec![
            Function::sync(
                "from_event",
                None,
                params![("event", "&Event")],
                "pub fn from_event(event: &Event) -> Result<NappletManifest, ParseError>",
                "Decodes a NIP-5D manifest (5129, 15129, or 35129) from `event`.",
                |call| {
                    NappletManifest::from_event(call.event(0)?)
                        .map(|manifest| app(NappletManifestObject(manifest)))
                        .map_err(|error| Failure::Call(error.to_string()))
                },
            ),
            Function::sync(
                "d_tag",
                Some(Receiver::Ref),
                params![],
                "pub fn d_tag(&self) -> &str",
                "The `d` tag value for NIP-5D's `(dTag, artifactHash)` tuple (empty for 5129/15129).",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    Ok(Value::Text(manifest.d_tag().to_owned()))
                },
            ),
            Function::sync(
                "display_title",
                Some(Receiver::Ref),
                params![],
                "pub fn display_title(&self) -> Option<&str>",
                "The display label: `title`, else `identifier` (`d` tag), else `null`.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    Ok(manifest
                        .display_title()
                        .map_or(Value::Null, |t| Value::Text(t.to_owned())))
                },
            ),
            Function::sync(
                "reference",
                Some(Receiver::Ref),
                params![],
                "pub fn reference(&self) -> NappletRef",
                "The typed NappletRef addressing this manifest.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    Ok(app(NappletRefObject(manifest.reference())))
                },
            ),
            Function::sync(
                "coordinate",
                Some(Receiver::Ref),
                params![],
                "pub fn coordinate(&self) -> Option<Coordinate>",
                "The replaceable/addressable coordinate for 15129/35129, or `null` for 5129 snapshots.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    Ok(manifest
                        .coordinate()
                        .map_or(Value::Null, |coord| Value::Text(coord.to_string())))
                },
            ),
            Function::sync(
                "eligible_intents",
                Some(Receiver::Ref),
                params![],
                "pub fn eligible_intents(&self) -> Vec<&NappletIntent>",
                "Advertised `i` intents whose `napplet:<archetype>/<action>` archetype is also declared in `z`.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    let items = manifest
                        .eligible_intents()
                        .into_iter()
                        .map(render_intent)
                        .map(Value::from_json)
                        .collect();
                    Ok(Value::List(items))
                },
            ),
            Function::sync(
                "supports_intent",
                Some(Receiver::Ref),
                params![("identity", "&str")],
                "pub fn supports_intent(&self, identity: &str) -> bool",
                "Whether this manifest advertises an eligible intent matching `identity`.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    let identity = call.convert(0, convert::text)?;
                    Ok(Value::Bool(manifest.supports_intent(&identity)))
                },
            ),
            Function::sync(
                "missing_capabilities",
                Some(Receiver::Ref),
                params![("available", "Vec<String>")],
                "pub fn missing_capabilities(&self, available: Vec<String>) -> Vec<&str>",
                "Declared required capabilities (`R`) absent from `available`, in manifest order.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    let available = call.convert(0, |v| convert::list(v, convert::text))?;
                    Ok(Value::List(
                        manifest
                            .missing_capabilities(&available)
                            .into_iter()
                            .map(|domain| Value::Text(domain.to_owned()))
                            .collect(),
                    ))
                },
            ),
            Function::sync(
                "is_supported_by",
                Some(Receiver::Ref),
                params![("available", "Vec<String>")],
                "pub fn is_supported_by(&self, available: Vec<String>) -> bool",
                "Whether every required capability (`R`) declared by this manifest is in `available`.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    let available = call.convert(0, |v| convert::list(v, convert::text))?;
                    Ok(Value::Bool(manifest.is_supported_by(&available)))
                },
            ),
            Function::sync(
                "exposed_capabilities",
                Some(Receiver::Ref),
                params![("available", "Vec<String>")],
                "pub fn exposed_capabilities(&self, available: Vec<String>) -> Vec<&str>",
                "Capabilities in `(R ∪ O) ∩ available`, deduplicated in declaration order.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    let available = call.convert(0, |v| convert::list(v, convert::text))?;
                    Ok(Value::List(
                        manifest
                            .exposed_capabilities(&available)
                            .into_iter()
                            .map(|domain| Value::Text(domain.to_owned()))
                            .collect(),
                    ))
                },
            ),
            Function::sync(
                "is_intent_handler_for",
                Some(Receiver::Ref),
                params![("available", "Vec<String>")],
                "pub fn is_intent_handler_for(&self, available: Vec<String>) -> bool",
                "Whether this manifest can act as a NAP-INTENT handler on a shell providing `available`.",
                |call| {
                    let manifest = &call.app::<NappletManifestObject>()?.0;
                    let available = call.convert(0, |v| convert::list(v, convert::text))?;
                    Ok(Value::Bool(manifest.is_intent_handler_for(&available)))
                },
            ),
        ],
    )
    .with_widget(NappletManifestCard)
}

fn napplet_widget_type() -> TypeBinding {
    TypeBinding::new(
        "NappletWidget",
        vec![
            Function::sync(
                "new",
                None,
                params![("started", "&ValueSubscription<NappletManifest>")],
                "REPL only: fn new(started: &ValueSubscription<NappletManifest>) -> NappletWidget",
                "Mounts a live status-bar chip and expandable card for an existing started napplet query without starting a second subscription.",
                |call| {
                    let started = manifest_subscription_arg(&call, 0)?;
                    Ok(app(NappletWidgetObject {
                        started: Arc::new(started),
                    }))
                },
            ),
            Function::sync(
                "close",
                Some(Receiver::Ref),
                params![],
                "REPL only: fn close(&self)",
                "Releases the relay REQs of the underlying napplet query.",
                |call| {
                    call.app::<NappletWidgetObject>()?.started.close();
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "stop",
                Some(Receiver::Ref),
                params![],
                "REPL only: fn stop(&self)",
                "Stops the underlying napplet query.",
                |call| {
                    call.app::<NappletWidgetObject>()?.started.stop();
                    Ok(Value::Null)
                },
            ),
        ],
    )
    .with_widget(LiveNappletCard)
}

// --- AppObjects & conversions ---

struct NappletKindObject(NappletKind);

impl AppObject for NappletKindObject {
    fn type_name(&self) -> &'static str {
        "NappletKind"
    }

    fn render(&self) -> serde_json::Value {
        json!(kind_name(self.0))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct NappletRefObject(NappletRef);

impl AppObject for NappletRefObject {
    fn type_name(&self) -> &'static str {
        "NappletRef"
    }

    fn render(&self) -> serde_json::Value {
        match &self.0 {
            NappletRef::Snapshot(id) => json!({ "Snapshot": id.to_hex() }),
            NappletRef::Root(author) => json!({ "Root": author.to_hex() }),
            NappletRef::Named { author, identifier } => json!({
                "Named": { "author": author.to_hex(), "identifier": identifier }
            }),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct NappletConventionObject(NappletConvention);

impl AppObject for NappletConventionObject {
    fn type_name(&self) -> &'static str {
        "NappletConvention"
    }

    fn render(&self) -> serde_json::Value {
        json!({
            "archetype": self.0.archetype,
            "action": self.0.action,
            "identity": self.0.as_identity(),
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(crate) struct NappletManifestObject(pub(crate) NappletManifest);

impl AppObject for NappletManifestObject {
    fn type_name(&self) -> &'static str {
        "NappletManifest"
    }

    fn summary_line(&self) -> Option<String> {
        Some(manifest_summary_line(&self.0))
    }

    fn field(&self, name: &str) -> Option<Value> {
        match name {
            "pubkey" => Some(native!(PublicKey, self.0.pubkey)),
            "kind" => Some(app(NappletKindObject(self.0.kind))),
            _ => None,
        }
    }

    fn render(&self) -> serde_json::Value {
        let m = &self.0;
        json!({
            "id": m.id.to_hex(),
            "pubkey": m.pubkey.to_hex(),
            "created_at": m.created_at.as_secs(),
            "kind": kind_name(m.kind),
            "identifier": m.identifier,
            "artifact_hash": m.artifact_hash,
            "title": m.title,
            "description": m.description,
            "required_capabilities": m.required_capabilities,
            "optional_capabilities": m.optional_capabilities,
            "archetypes": m.archetypes,
            "intents": m.intents.iter().map(render_intent).collect::<Vec<_>>(),
            "servers": m.servers,
            "icon": m.icon.as_ref().map(|icon| json!({
                "sha256": icon.sha256,
                "mime_type": icon.mime_type,
                "extension": icon.extension(),
            })),
            "screenshots": m.screenshots.iter().map(render_media).collect::<Vec<_>>(),
            "preview": m.preview.as_ref().map(render_media),
            "source": m.source,
            "source_commit": m.source_commit,
            "source_archive": m.source_archive.as_ref().map(|archive| json!({
                "url": archive.url,
                "sha256": archive.sha256,
                "mime_type": archive.mime_type,
            })),
            "parent": m.parent.as_ref().map(ToString::to_string),
            "root": m.root.as_ref().map(ToString::to_string),
            "tags": m.tags,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn kind_name(kind: NappletKind) -> &'static str {
    match kind {
        NappletKind::Snapshot => "Snapshot",
        NappletKind::Root => "Root",
        NappletKind::Named => "Named",
    }
}

fn render_intent(intent: &fava_napplets::NappletIntent) -> serde_json::Value {
    json!({
        "identity": intent.identity,
        "params": intent.params,
        "convention": intent.convention().map(|c| json!({
            "archetype": c.archetype,
            "action": c.action,
        })),
    })
}

fn render_media(media: &fava_napplets::NappletMedia) -> serde_json::Value {
    json!({
        "sha256": media.sha256,
        "mime_type": media.mime_type,
        "dimensions": media.dimensions.map(|d| json!({ "width": d.width, "height": d.height })),
        "size": media.size,
        "duration": media.duration.map(|d| d.as_secs_f64()),
        "alt": media.alt,
    })
}

fn manifest_query(query: fava::LiveQuery<NappletManifest>) -> Value {
    native!(
        LiveQuery,
        Query::new(
            query,
            |manifest| app(NappletManifestObject(manifest.clone())),
            |value| {
                convert::app_object::<NappletManifestObject>(value, "NappletManifest")
                    .map(|wrapped| wrapped.0.clone())
            },
        )
    )
}

fn convert_filter(value: &Value) -> Result<fava::Filter, String> {
    match value {
        Value::Native(Native::Filter(filter)) => Ok(filter.clone()),
        other => convert::filter(other),
    }
}

fn convert_coordinate(value: &Value) -> Result<Coordinate, String> {
    let text = convert::text(value)?;
    text.parse::<Coordinate>()
        .map_err(|error| error.to_string())
}

fn manifest_subscription_arg(
    call: &crate::module::Call,
    index: usize,
) -> Result<crate::query::Started, Failure> {
    let expected = || {
        Failure::repl(
            "expected a started ValueSubscription<NappletManifest> from `$fava.napplet(..).start()` or `$fava.napplets*(..).start()`",
        )
    };
    let Value::Native(Native::ValueSubscription(started)) = call.arg(index) else {
        return Err(expected());
    };
    if started
        .set_view()
        .live::<BTreeSet<NappletManifest>>()
        .is_none()
    {
        return Err(expected());
    }
    Ok(started.clone())
}

fn extract_manifest_list(value: &Value) -> Result<Vec<NappletManifest>, Failure> {
    match value {
        Value::Native(Native::ValueSubscription(started)) => {
            if started
                .set_view()
                .live::<BTreeSet<NappletManifest>>()
                .is_none()
            {
                return Err(Failure::repl(
                    "expected a Vec<NappletManifest> or started ValueSubscription<NappletManifest>",
                ));
            }
            Ok(read_manifests(started))
        }
        Value::List(items) => items
            .iter()
            .map(|item| {
                convert::app_object::<NappletManifestObject>(item, "NappletManifest")
                    .map(|wrapped| wrapped.0.clone())
                    .map_err(Failure::repl)
            })
            .collect(),
        _ => Err(Failure::repl(
            "expected a Vec<NappletManifest> or started ValueSubscription<NappletManifest>",
        )),
    }
}

struct ParsedTarget {
    reference: NappletRef,
    relays: Vec<String>,
    kind: NappletKind,
}

fn valid_relay_hints(relays: Vec<String>) -> Vec<String> {
    relays
        .into_iter()
        .filter(|hint| RelayUrl::parse(hint).is_ok())
        .collect()
}

fn parse_napplet_target(input: &str) -> Result<ParsedTarget, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("expected a NIP-19 napplet link (naddr1, nevent1, note1, npub1, nprofile1) or coordinate (`15129:<hex>:`, `35129:<hex>:<d>`)".to_owned());
    }
    let stripped = trimmed.strip_prefix("nostr:").unwrap_or(trimmed);

    if stripped.len() == 64 && stripped.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(
            "bare 64-char hex is ambiguous between a 5129 snapshot event ID and a 15129 author pubkey; pass `naddr1…`, `nevent1…`, `npub1…`, `15129:<hex>:`, or use `NappletRef::snapshot(...)` / `NappletRef::root(...)`".to_owned(),
        );
    }

    if let Ok(decoded) = decode_nip19(stripped) {
        return match decoded {
            Nip19::Naddr {
                identifier,
                public_key,
                kind,
                relays,
            } => {
                let kind_u16 = u16::try_from(kind)
                    .map_err(|_| format!("naddr kind {kind} is not a NIP-5D manifest kind"))?;
                let coord = Coordinate::new(kind_u16, public_key).identifier(identifier);
                let reference = NappletRef::try_from(coord).map_err(|e| e.to_string())?;
                let kind = reference.kind();
                Ok(ParsedTarget {
                    reference,
                    relays: valid_relay_hints(relays),
                    kind,
                })
            }
            Nip19::Nevent {
                id, relays, kind, ..
            } => {
                if let Some(kind_val) = kind
                    && kind_val != u32::from(KIND_NAPPLET_SNAPSHOT)
                {
                    return Err(format!(
                        "nevent kind {kind_val} is not a NIP-5D snapshot (5129); use `naddr1…` for kind 15129 or 35129"
                    ));
                }
                Ok(ParsedTarget {
                    reference: NappletRef::snapshot(id),
                    relays: valid_relay_hints(relays),
                    kind: NappletKind::Snapshot,
                })
            }
            Nip19::Note(id) => Ok(ParsedTarget {
                reference: NappletRef::snapshot(id),
                relays: Vec::new(),
                kind: NappletKind::Snapshot,
            }),
            Nip19::Npub(public_key) => Ok(ParsedTarget {
                reference: NappletRef::root(public_key),
                relays: Vec::new(),
                kind: NappletKind::Root,
            }),
            Nip19::Nprofile { public_key, relays } => Ok(ParsedTarget {
                reference: NappletRef::root(public_key),
                relays: valid_relay_hints(relays),
                kind: NappletKind::Root,
            }),
            Nip19::Nsec(_) | Nip19::Nrelay(_) => Err(
                "expected naddr1, nevent1, note1, npub1, nprofile1, or a NIP-5D coordinate"
                    .to_owned(),
            ),
        };
    }

    if let Ok(coord) = stripped.parse::<Coordinate>() {
        let reference = NappletRef::try_from(coord).map_err(|e| e.to_string())?;
        let kind = reference.kind();
        return Ok(ParsedTarget {
            reference,
            relays: Vec::new(),
            kind,
        });
    }

    Err(format!(
        "cannot parse `{trimmed}` as a NIP-5D target; expected `naddr1…` ({KIND_NAPPLET_ROOT}/{KIND_NAPPLET_NAMED}), `nevent1…`/`note1…` ({KIND_NAPPLET_SNAPSHOT}), `npub1…`/`nprofile1…` ({KIND_NAPPLET_ROOT}), or `15129:<hex>:` / `35129:<hex>:<d>`"
    ))
}

fn parse_capabilities(input: &str) -> Vec<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for part in trimmed.split(',') {
        let domain = part.trim();
        if !domain.is_empty() && seen.insert(domain.to_owned()) {
            out.push(domain.to_owned());
        }
    }
    out
}

async fn await_first_manifest(started: &crate::query::Started) -> Option<NappletManifest> {
    let live = started.set_view().live::<BTreeSet<NappletManifest>>()?;
    let requests = started.requests();
    let deadline = tokio::time::Instant::now() + AWAIT_TIMEOUT;
    loop {
        let mut changes = vec![live.changes(), requests.changes()];
        let current_requests = requests.snapshot();
        for request in current_requests.iter() {
            changes.push(request.progress.changes());
        }
        if let Some(first) = live.snapshot().iter().next().cloned() {
            return Some(first);
        }
        if !current_requests.is_empty() && all_requests_settled(&current_requests) {
            return live.snapshot().iter().next().cloned();
        }
        match tokio::time::timeout_at(deadline, crate::wait::any_changed(changes)).await {
            Ok(Ok(())) => continue,
            Ok(Err(_)) | Err(_) => return live.snapshot().iter().next().cloned(),
        }
    }
}

async fn await_catalog_eose(started: &crate::query::Started) -> Vec<NappletManifest> {
    let Some(live) = started.set_view().live::<BTreeSet<NappletManifest>>() else {
        return Vec::new();
    };
    let requests = started.requests();
    let deadline = tokio::time::Instant::now() + AWAIT_TIMEOUT;
    loop {
        let mut changes = vec![live.changes(), requests.changes()];
        let current_requests = requests.snapshot();
        for request in current_requests.iter() {
            changes.push(request.progress.changes());
        }
        if !current_requests.is_empty() && all_requests_settled(&current_requests) {
            return live.snapshot().iter().cloned().collect();
        }
        match tokio::time::timeout_at(deadline, crate::wait::any_changed(changes)).await {
            Ok(Ok(())) => continue,
            Ok(Err(_)) | Err(_) => return live.snapshot().iter().cloned().collect(),
        }
    }
}

fn all_requests_settled(requests: &[fava::RelayRequest]) -> bool {
    requests.iter().all(|request| {
        let progress = request.progress.snapshot();
        progress.eose || matches!(progress.state, ReqState::Closed(_))
    })
}

#[cfg(test)]
mod tests {
    use fava_nip19::encode;
    use fava_primitives::{EventId, PublicKey};

    use super::*;

    #[test]
    fn parse_napplet_target_decodes_nip19_links_and_coordinates_and_rejects_ambiguous_hex() {
        let key = PublicKey::from_byte_array([0x11; 32]);
        let id = EventId::from_byte_array([0x22; 32]);

        let naddr = encode(&Nip19::Naddr {
            identifier: "notes".into(),
            public_key: key,
            kind: 35129,
            relays: vec![
                "wss://relay.example".into(),
                "not-a-relay-url".into(),
                "https://not-ws.example".into(),
            ],
        })
        .unwrap();
        let parsed = parse_napplet_target(&naddr).unwrap();
        assert_eq!(parsed.reference, NappletRef::named(key, "notes").unwrap());
        assert_eq!(parsed.relays, vec!["wss://relay.example"]);
        assert_eq!(parsed.kind, NappletKind::Named);

        // `nostr:` URI prefix is accepted too.
        let prefixed = parse_napplet_target(&format!("nostr:{naddr}")).unwrap();
        assert_eq!(prefixed.reference, parsed.reference);

        let nevent = encode(&Nip19::Nevent {
            id,
            relays: vec!["wss://hint.example".into()],
            author: Some(key),
            kind: Some(5129),
        })
        .unwrap();
        let snap = parse_napplet_target(&nevent).unwrap();
        assert_eq!(snap.reference, NappletRef::snapshot(id));
        assert_eq!(snap.relays, vec!["wss://hint.example"]);
        assert_eq!(snap.kind, NappletKind::Snapshot);

        let wrong_kind_nevent = encode(&Nip19::Nevent {
            id,
            relays: vec![],
            author: None,
            kind: Some(1),
        })
        .unwrap();
        assert!(parse_napplet_target(&wrong_kind_nevent).is_err());

        let npub = encode(&Nip19::Npub(key)).unwrap();
        let root = parse_napplet_target(&npub).unwrap();
        assert_eq!(root.reference, NappletRef::root(key));
        assert_eq!(root.kind, NappletKind::Root);

        let coord = format!("35129:{}:cal", key.to_hex());
        let from_coord = parse_napplet_target(&coord).unwrap();
        assert_eq!(from_coord.reference, NappletRef::named(key, "cal").unwrap());

        // Bare 64-char hex is rejected as ambiguous rather than guessed.
        let err = parse_napplet_target(&key.to_hex()).err().unwrap();
        assert!(err.contains("ambiguous"), "{err}");
    }

    #[test]
    fn parse_capabilities_handles_csv_dedup_and_none() {
        assert_eq!(
            parse_capabilities("relay, signer , relay, theme"),
            vec!["relay", "signer", "theme"]
        );
        assert!(parse_capabilities("none").is_empty());
        assert!(parse_capabilities("  ").is_empty());
    }

    #[test]
    fn manifest_kind_field_returns_typed_napplet_kind_matching_text_equality() {
        use fava_event_builder::{Draft, EventBuilder};
        use fava_primitives::{Tag, Timestamp};

        let author = PublicKey::from_byte_array([0x33; 32]);
        let event = EventBuilder::new()
            .kind(KIND_NAPPLET_NAMED)
            .created_at(Timestamp::from_secs(1_700_000_000))
            .tag(Tag::identifier("notes"))
            .tag(Tag::custom(
                "x",
                ["186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99"],
            ))
            .finalize(author)
            .unwrap();
        let manifest = NappletManifestObject(NappletManifest::from_event(&event).unwrap());
        let kind_val = manifest.field("kind").expect("kind field present");
        let Value::Native(Native::App(obj)) = &kind_val else {
            panic!("expected typed NappletKind AppObject");
        };
        assert_eq!(
            obj.as_any()
                .downcast_ref::<NappletKindObject>()
                .map(|k| k.0),
            Some(NappletKind::Named)
        );
        assert_eq!(kind_val.to_json(), json!("Named"));
    }
}
