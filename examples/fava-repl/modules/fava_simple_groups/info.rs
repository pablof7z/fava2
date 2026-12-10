//! Terminal presentation of the group records delivered by the connected relay.

use std::sync::Arc;
use std::time::Duration;

use fava::{Backfill, LatestQuery};
use fava_simple_groups::{SimpleGroupAdmins, SimpleGroupMembers, SimpleGroupMetadata};
use ratatui::text::{Line, Text};

use super::super::{params, presentation};
use super::Group;
use crate::bindings::card::{AMBER, DIM, FG, GREEN, bold, count, styled};
use crate::convert;
use crate::module::{Failure, Function};
use crate::render::Card;

pub(super) fn function() -> Function {
    Function::asynchronous(
        "simple_group_info_card",
        None,
        params![("fava", "&Fava"), ("group", "&SimpleGroup")],
        "REPL only: fn simple_group_info_card(fava: &Fava, group: &SimpleGroup) -> PresentationWidget",
        "Shows the metadata, administrators and members delivered by a group's relay.",
        |call| async move {
            let fava = call.convert(0, convert::fava)?;
            let group = &convert::app_object::<Group>(call.arg(1), "SimpleGroup")
                .map_err(Failure::repl)?
                .0;
            let [relay] = group.relays() else {
                return Err(Failure::repl(
                    "Select a group on one relay to view its information.",
                ));
            };
            let Some((_, metadata)) = group.metadata(fava).pop() else {
                return Err(Failure::repl("No metadata read for this relay."));
            };
            let Some((_, admins)) = group.admins(fava).pop() else {
                return Err(Failure::repl("No admin read for this relay."));
            };
            let Some((_, members)) = group.members(fava).pop() else {
                return Err(Failure::repl("No member read for this relay."));
            };
            let (metadata, admins, members) =
                tokio::join!(read(metadata), read(admins), read(members));
            Ok(presentation::snapshot(card(
                group.id(),
                relay.as_str(),
                metadata.as_ref().as_ref(),
                admins.as_ref().as_ref(),
                members.as_ref().as_ref(),
            )))
        },
    )
}

async fn read<T: Send + Sync + 'static>(query: LatestQuery<T>) -> Arc<Option<T>> {
    let read = query.close_on_eose().start();
    let mut backfill = read.backfill();
    // A disconnected relay or a refused request may never send EOSE. Return the
    // partial information we do have rather than holding all three sections.
    let _ = tokio::time::timeout(Duration::from_secs(5), async {
        while *backfill.snapshot() == Backfill::Pending {
            if backfill.changed().await.is_err() {
                break;
            }
        }
    })
    .await;
    read.live().snapshot()
}

fn card(
    id: &str,
    relay: &str,
    metadata: Option<&SimpleGroupMetadata>,
    admins: Option<&SimpleGroupAdmins>,
    members: Option<&SimpleGroupMembers>,
) -> Card {
    let mut lines = vec![
        Line::from(bold(id.to_owned(), FG)),
        Line::from(styled(relay.to_owned(), DIM)),
    ];
    lines.push(Line::from(bold("Metadata", FG)));
    if let Some(metadata) = metadata {
        for (label, value) in [
            ("Name", &metadata.name),
            ("About", &metadata.about),
            ("Picture", &metadata.picture),
            ("Banner", &metadata.banner),
            ("Parent", &metadata.parent),
        ] {
            if let Some(value) = value.as_deref() {
                for (i, line) in value.lines().enumerate() {
                    let prefix = if i == 0 {
                        format!("  {label}  ")
                    } else {
                        "  ".to_owned()
                    };
                    lines.push(Line::from(vec![
                        styled(prefix, DIM),
                        styled(line.to_owned(), FG),
                    ]));
                }
            }
        }
        let mut access = vec![styled("  ", DIM)];
        access.push(if metadata.closed {
            styled("Closed", AMBER)
        } else {
            styled("Open", GREEN)
        });
        for (flag, label) in [
            (metadata.private, "  Private"),
            (metadata.restricted, "  Restricted"),
            (metadata.hidden, "  Hidden"),
        ] {
            if flag {
                access.push(styled(label, DIM));
            }
        }
        lines.push(Line::from(access));
        if metadata.livekit {
            lines.push(Line::from(styled("  LiveKit", DIM)));
        }
        if let Some(kinds) = &metadata.supported_kinds {
            let kinds: Vec<_> = kinds.iter().map(u16::to_string).collect();
            lines.push(Line::from(styled(
                format!("  Supported kinds  {}", kinds.join(", ")),
                DIM,
            )));
        }
        if !metadata.children.is_empty() {
            lines.push(Line::from(styled(
                format!("  Children  {}", metadata.children.join(", ")),
                DIM,
            )));
        }
    } else {
        lines.push(unavailable());
    }
    let heading = |label: &str, size: Option<usize>, noun: &str| {
        Line::from(bold(
            size.map_or_else(
                || label.to_owned(),
                |size| format!("{label} · {}", count(size, noun)),
            ),
            FG,
        ))
    };
    lines.push(heading(
        "Admins",
        admins.map(|state| state.admins.len()),
        "admin",
    ));
    if let Some(admins) = admins {
        for admin in &admins.admins {
            lines.push(Line::from(vec![
                styled(format!("  {}", admin.pubkey.to_hex()), FG),
                styled(format!("  {}", admin.roles.join(", ")), DIM),
            ]));
        }
    } else {
        lines.push(unavailable());
    }
    lines.push(heading(
        "Members",
        members.map(|state| state.members.len()),
        "member",
    ));
    if let Some(members) = members {
        for member in &members.members {
            lines.push(Line::from(styled(format!("  {}", member.to_hex()), FG)));
        }
    } else {
        lines.push(unavailable());
    }
    Card::new(Text::from(lines))
}

fn unavailable() -> Line<'static> {
    Line::from(styled("  Unavailable from this relay", DIM))
}
