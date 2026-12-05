//! Protocol conversions around ordinary native query descriptions.

use fava::LiveQuery;
use fava_primitives::{PublicKey, RelayUrl};
use fava_simple_groups::{SimpleGroup, SimpleGroupMetadata, SimpleGroupQueries};

use super::super::fava_feed::Sources;
use super::super::objects::app;
use super::super::{native, params};
use super::{Group, Metadata, group, metadata};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::query::Query;
use crate::value::{Native, Value};

type Attributed = (PublicKey, SimpleGroup);

pub(super) fn register(module: Module) -> Module {
    let mut module = module.function(Function::sync(
        "simple_groups_saved_by", None,
        params![("fava", "&Fava"), ("authors", "impl Values<PublicKey>")],
        "pub fn simple_groups_saved_by(fava: &Fava, authors: impl Values<PublicKey>) -> LiveQuery<(PublicKey, SimpleGroup)>",
        "Public saved-group rows, retaining each person and the original hinted relay URLs.",
        |call| {
            let fava = call.convert(0, convert::fava)?;
            let authors = call.convert(1, |v| convert::values(v, convert::public_key))?;
            Ok(attributed(authors.apply(|parts| fava_simple_groups::simple_groups_saved_by(fava, parts))))
        },
    ));
    for (name, signature, member) in [
        (
            "simple_groups_admined_by",
            "pub fn simple_groups_admined_by(fava: &Fava, people: impl Values<PublicKey> + Clone, group_hosts: impl IntoIterator<Item = RelayUrl>) -> LiveQuery<(PublicKey, SimpleGroup)>",
            false,
        ),
        (
            "simple_groups_membered_by",
            "pub fn simple_groups_membered_by(fava: &Fava, people: impl Values<PublicKey> + Clone, group_hosts: impl IntoIterator<Item = RelayUrl>) -> LiveQuery<(PublicKey, SimpleGroup)>",
            true,
        ),
    ] {
        module = module.function(Function::sync(
            name,
            None,
            params![
                ("fava", "&Fava"),
                ("people", "impl Values<PublicKey> + Clone"),
                ("group_hosts", "impl IntoIterator<Item = RelayUrl>")
            ],
            signature,
            "Published group-state rows naming the selected people, on the supplied group hosts.",
            move |call| {
                let fava = call.convert(0, convert::fava)?;
                let people = call.convert(1, |v| convert::values(v, convert::public_key))?;
                let hosts = call.convert(2, hosts)?;
                Ok(attributed(people.apply(|parts| {
                    if member {
                        fava_simple_groups::simple_groups_membered_by(fava, parts, hosts)
                    } else {
                        fava_simple_groups::simple_groups_admined_by(fava, parts, hosts)
                    }
                })))
            },
        ));
    }
    module.function(Function::sync(
        "simple_groups_on", None,
        params![("fava", "&Fava"), ("relay", "RelayUrl")],
        "pub fn simple_groups_on(fava: &Fava, relay: RelayUrl) -> LiveQuery<(PublicKey, SimpleGroupMetadata)>",
        "The host's discovered metadata with each metadata event's relay pubkey.",
        |call| {
            let fava = call.convert(0, convert::fava)?;
            let relay = call.convert(1, convert::relay_url)?;
            Ok(native!(LiveQuery, Query::new(fava_simple_groups::simple_groups_on(fava, relay),
                |(relay_pubkey, state)| record([("relay_pubkey", key(*relay_pubkey)), ("metadata", metadata(Some(state.clone())))]),
                |v| { let fields = fields(v)?; Ok((convert::public_key(field(fields, "relay_pubkey")?)?, state(field(fields, "metadata")?)?)) },
            )))
        },
    )).with_extension(TypeBinding::new("LiveQuery", vec![
        Function::sync("with_metadata", Some(Receiver::Value), params![("fava", "&Fava")],
            "fn with_metadata(self, fava: &Fava) -> LiveQuery<(PublicKey, SimpleGroup, Option<SimpleGroupMetadata>)>",
            "Enriches attributed simple-group rows; unknown metadata stays null without dropping the person or handle.",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                let query = attributed_this(&call)?;
                Ok(native!(LiveQuery, Query::new(query.with_metadata(fava),
                    |(person, handle, state)| record([("person", key(*person)), ("group", group(handle.clone())), ("metadata", metadata(state.clone()))]),
                    |v| { let fields = fields(v)?; let (person, group) = row(v)?; Ok((person, group, convert::optional(field(fields, "metadata")?, state)?)) },
                )))
            }),
        Function::sync("content_subscriptions", Some(Receiver::Value),
            params![("fava", "&Fava"), ("configure", "impl Fn(Filter) -> Filter + Send + Sync + 'static")],
            "fn content_subscriptions(self, fava: &Fava, configure: impl Fn(Filter) -> Filter + Send + Sync + 'static) -> SubscriptionSet<SimpleGroup>",
            "A lazy native source description for Feed::new. The configuration record is applied to each fresh group filter.",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                let config = call.convert(1, convert::filter_configuration)?;
                Ok(app(Sources::new(attributed_this(&call)?.content_subscriptions(fava, move |filter| config.apply(filter)))))
            }),
    ]))
}

pub(super) fn handle_functions() -> Vec<Function> {
    [false, true].into_iter().map(|member| Function::sync(
        if member { "members" } else { "admins" }, Some(Receiver::Ref), params![("fava", "&Fava")],
        if member { "pub fn members(&self, fava: &Fava) -> Vec<(RelayUrl, LiveQuery<(PublicKey, PublicKey)>)>" }
        else { "pub fn admins(&self, fava: &Fava) -> Vec<(RelayUrl, LiveQuery<(PublicKey, SimpleGroupAdmin)>)>" },
        "One native query per selected relay, with the state event's relay pubkey and each published entry.",
        move |call| {
            let fava = call.convert(0, convert::fava)?;
            let handle = &call.app::<Group>()?.0;
            let rows = if member {
                handle.members(fava).into_iter().map(|(host, query)| (host, Query::new(query,
                    |(relay_pubkey, member_pubkey)| record([("relay_pubkey", key(*relay_pubkey)), ("member", key(*member_pubkey))]),
                    |v| { let f = fields(v)?; Ok((convert::public_key(field(f,"relay_pubkey")?)?, convert::public_key(field(f,"member")?)?)) },
                ))).collect::<Vec<_>>()
            } else {
                handle.admins(fava).into_iter().map(|(host, query)| (host, Query::new(query,
                    |(relay_pubkey, admin)| record([("relay_pubkey", key(*relay_pubkey)), ("pubkey", key(admin.pubkey)), ("roles", Value::List(admin.roles.iter().cloned().map(Value::Text).collect()))]),
                    |v| { let f = fields(v)?; Ok((convert::public_key(field(f,"relay_pubkey")?)?, fava_simple_groups::SimpleGroupAdmin { pubkey: convert::public_key(field(f,"pubkey")?)?, roles: convert::list(field(f,"roles")?, convert::text)? })) },
                ))).collect()
            };
            Ok(Value::List(rows.into_iter().map(|(relay, query)| record([("relay", Value::Text(relay.to_string())), ("query", native!(LiveQuery, query))])).collect()))
        },
    )).collect()
}

fn attributed(query: LiveQuery<Attributed>) -> Value {
    native!(
        LiveQuery,
        Query::new(
            query,
            |(person, handle)| record([("person", key(*person)), ("group", group(handle.clone()))]),
            row
        )
    )
}
fn attributed_this(call: &crate::module::Call) -> Result<LiveQuery<Attributed>, Failure> {
    match &call.this {
        Some(Value::Native(Native::LiveQuery(query))) => query
            .get()
            .ok_or_else(|| Failure::repl("expected an attributed SimpleGroup query")),
        _ => Err(Failure::repl("expected LiveQuery")),
    }
}
fn row(value: &Value) -> Result<Attributed, String> {
    let f = fields(value)?;
    Ok((
        convert::public_key(field(f, "person")?)?,
        convert::app_object::<Group>(field(f, "group")?, "SimpleGroup")?
            .0
            .clone(),
    ))
}
fn state(value: &Value) -> Result<SimpleGroupMetadata, String> {
    Ok(
        convert::app_object::<Metadata>(value, "SimpleGroupMetadata")?
            .0
            .clone(),
    )
}
fn hosts(value: &Value) -> Result<Vec<RelayUrl>, String> {
    convert::list(value, convert::relay_url)
}
fn fields(value: &Value) -> Result<&std::collections::BTreeMap<String, Value>, String> {
    match value {
        Value::Object(fields) => Ok(fields),
        _ => Err("expected an attributed query row".to_owned()),
    }
}
fn field<'a>(
    fields: &'a std::collections::BTreeMap<String, Value>,
    name: &str,
) -> Result<&'a Value, String> {
    fields
        .get(name)
        .ok_or_else(|| format!("missing row field {name}"))
}
fn key(value: PublicKey) -> Value {
    Value::Native(Native::PublicKey(value))
}
fn record<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(name, v)| (name.to_owned(), v))
            .collect(),
    )
}
