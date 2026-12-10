//! A detached card for the groups already discovered by an active relay query.

use std::collections::BTreeSet;

use fava_primitives::PublicKey;
use fava_simple_groups::{SimpleGroup, SimpleGroupMetadata};
use ratatui::text::{Line, Text};

use crate::bindings::card::{AMBER, DIM, FG, GREEN, bold, count, styled};
use crate::convert;
use crate::module::{Call, Failure, Function};
use crate::render::Card;
use crate::value::{Native, Value};

use super::super::{params, presentation};

type Rows = BTreeSet<(PublicKey, SimpleGroupMetadata)>;

pub(super) fn function() -> Function {
    Function::sync(
        "hosted_groups_card",
        None,
        params![(
            "hosted",
            "&ValueSubscription<(PublicKey, SimpleGroupMetadata)>"
        )],
        "REPL only: fn hosted_groups_card(hosted: &ValueSubscription<(PublicKey, SimpleGroupMetadata)>) -> PresentationWidget",
        "Formats a snapshot of an existing relay discovery query as a card.",
        |call| Ok(presentation::snapshot(card(rows(&call)?.as_ref()))),
    )
}

fn rows(call: &Call) -> Result<std::sync::Arc<Rows>, Failure> {
    let expected = || {
        Failure::repl("expected a started hosted group list from `simple_groups_on(..).start()`")
    };
    let Value::Native(Native::ValueSubscription(started)) = call.arg(0) else {
        return Err(expected());
    };
    let rows = started.set_view().live::<Rows>().ok_or_else(expected)?;
    Ok(rows.snapshot())
}

pub(super) fn select() -> Function {
    Function::sync(
        "hosted_group",
        None,
        params![
            ("hosted", "&ValueSubscription"),
            ("relay", "&str"),
            ("channel", "Option<&str>"),
            ("selected", "Option<&SimpleGroup>")
        ],
        "REPL only: fn hosted_group(hosted: &ValueSubscription, relay: &str, channel: Option<&str>, selected: Option<&SimpleGroup>) -> SimpleGroup",
        "Selects a hosted group by ID or discovered name, with the current selection as the default. Does not join.",
        |call| {
            let channel = call.convert(2, |value| convert::optional(value, convert::text))?;
            let Some(channel) = channel else {
                if matches!(call.arg(3), Value::Null) {
                    return Err(Failure::repl(
                        "Specify a channel by ID or name. Use /list-groups to see discovered channels.",
                    ));
                }
                return Ok(call.arg(3).clone());
            };
            let relay = call.convert(1, convert::text)?;
            let discovered = rows(&call)?;
            let id = group_id(&discovered, &channel)?;
            SimpleGroup::new(id, [relay])
                .map(super::group)
                .map_err(|error| Failure::call(&error))
        },
    )
}

fn group_id<'a>(rows: &'a Rows, channel: &'a str) -> Result<&'a str, Failure> {
    if rows.iter().any(|(_, group)| group.id == channel) {
        return Ok(channel);
    }

    let ids: BTreeSet<_> = match channel.strip_prefix('#') {
        Some(path) => {
            // Mosaico paths use group names; the optional parent field holds the parent ID.
            let mut parents = BTreeSet::from([None]);
            for segment in path.split('/') {
                parents = rows
                    .iter()
                    .map(|(_, group)| group)
                    .filter(|group| {
                        name(group) == segment && parents.contains(&group.parent.as_deref())
                    })
                    .map(|group| Some(group.id.as_str()))
                    .collect();
            }
            parents.into_iter().flatten().collect()
        }
        None => rows
            .iter()
            .map(|(_, group)| group)
            .filter(|group| name(group) == channel)
            .map(|group| group.id.as_str())
            .collect(),
    };
    match ids.len() {
        0 if channel.starts_with('#') => Err(Failure::repl(format!(
            "Channel {channel} has not been discovered. Use /list-groups to find its ID."
        ))),
        0 => Ok(channel),
        1 => Ok(*ids.first().expect("one matched group")),
        _ => Err(Failure::repl(format!(
            "Channel {channel} matches more than one group. Use a group ID from /list-groups."
        ))),
    }
}

fn name(group: &SimpleGroupMetadata) -> &str {
    group
        .name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&group.id)
}

fn card(rows: &Rows) -> Card {
    let mut groups: Vec<_> = rows.iter().map(|(_, group)| group).collect();
    groups.sort_by_cached_key(|group| (name(group).to_lowercase(), group.id.clone()));
    let mut lines = vec![Line::raw(format!(
        "Hosted groups · {}",
        count(groups.len(), "group")
    ))];

    if groups.is_empty() {
        lines.push(Line::from(styled("No groups discovered yet", DIM)));
    }
    for group in groups {
        let name = name(group);
        let mut fields = vec![bold(name.to_owned(), FG)];
        if name != group.id {
            fields.push(styled(format!("  {}", group.id), DIM));
        }
        fields.push(if group.closed {
            styled("  Closed", AMBER)
        } else {
            styled("  Open", GREEN)
        });
        for (visible, label) in [
            (group.private, "  Private"),
            (group.restricted, "  Restricted"),
            (group.hidden, "  Hidden"),
        ] {
            if visible {
                fields.push(styled(label, DIM));
            }
        }
        lines.push(Line::from(fields));
    }
    Card::new(Text::from(lines))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_primitives::Tag;
    use fava_simple_groups::KIND_SIMPLE_GROUP_METADATA;
    use fava_test_support::TestAccount;

    #[test]
    fn shows_names_ids_and_access_with_distinct_colors() {
        let signer = TestAccount::new("hosted-list").public_key();
        let metadata = |builder: EventBuilder| {
            let event = builder
                .kind(KIND_SIMPLE_GROUP_METADATA)
                .finalize(signer)
                .unwrap();
            (signer, SimpleGroupMetadata::from_event(&event).unwrap())
        };
        let rows = Rows::from([
            metadata(EventBuilder::new().tag(Tag::custom("d", ["open-room"]))),
            metadata(
                EventBuilder::new()
                    .tag(Tag::custom("d", ["win-the-day-app"]))
                    .tag(Tag::custom("name", ["Win the Day"]))
                    .tag(Tag::custom("closed", std::iter::empty::<&str>()))
                    .tag(Tag::custom("private", std::iter::empty::<&str>())),
            ),
        ]);
        let card = card(&rows);
        assert_eq!(
            card.plain(),
            "Hosted groups · 2 groups\nopen-room  Open\nWin the Day  win-the-day-app  Closed  Private"
        );
        let lines = card.lines(100);
        assert!(
            lines[2]
                .spans
                .iter()
                .any(|span| { span.content.trim() == "Open" && span.style.fg == Some(GREEN) })
        );
        assert!(
            lines[3]
                .spans
                .iter()
                .any(|span| { span.content.trim() == "Closed" && span.style.fg == Some(AMBER) })
        );
    }

    #[test]
    fn empty_discovery_has_a_plain_status() {
        assert_eq!(
            card(&Rows::new()).plain(),
            "Hosted groups · 0 groups\nNo groups discovered yet"
        );
    }
}
