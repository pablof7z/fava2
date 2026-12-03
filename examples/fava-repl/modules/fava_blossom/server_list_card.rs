//! Widgets for live (`Fava::blossom_servers`) and static (`ServerList`) kind-10063 media server
//! lists.
//!
//! `LiveServerListCard` holds only a `Weak<Live<Option<ServerList>>>`, so the screen never keeps
//! the underlying kind-10063 subscription alive after its variable drops.

use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use fava_blossom::{ServerList, ServerUrl};
use fava_event_builder::EventBuilderExt;
use fava_live::{Changes, Live};
use fava_nip19::Nip19;
use fava_primitives::PublicKey;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Widget as _};
use unicode_width::UnicodeWidthChar;

use super::ServerListObject;
use crate::bindings::card::{
    AMBER, BAR, BG, BLUE, DIM, FG, GREEN, Selection, badge, blank, bold, count, pad, row, short_id,
    styled,
};
use crate::bindings::objects::app;
use crate::render::Card;
use crate::value::{AppObject, LiveView, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

/// Maximum display columns for a server host on a status-bar chip.
const CHIP_HOST_MAX: usize = 20;

/// Plain snapshot of a live server list for card rendering.
pub(crate) struct ServerListFrame {
    pub(crate) key: Option<PublicKey>,
    pub(crate) list: Option<ServerList>,
    pub(crate) dropped: bool,
}

impl AppObject for ServerListFrame {
    fn type_name(&self) -> &'static str {
        "ServerList"
    }

    fn render(&self) -> serde_json::Value {
        match &self.list {
            Some(list) => serde_json::to_value(list.event_builder()).expect("a draft serializes"),
            None => serde_json::Value::Null,
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Per-instance widget attached to the `LiveView` returned by `Fava::blossom_servers(author)`.
pub(crate) struct LiveServerListCard {
    key: PublicKey,
    live: Weak<Live<Option<ServerList>>>,
}

impl LiveServerListCard {
    pub(crate) fn new(key: PublicKey, live: Weak<Live<Option<ServerList>>>) -> Self {
        Self { key, live }
    }
}

/// Widget registered on the `ServerList` type for static server-list values.
pub(crate) struct ServerListCard;

struct ServerListView<'a> {
    key: Option<PublicKey>,
    list: Option<&'a ServerList>,
    dropped: bool,
}

pub(crate) fn server_host(server: &ServerUrl) -> String {
    let url = server.as_str();
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    stripped.trim_end_matches('/').to_owned()
}

fn npub(key: PublicKey) -> String {
    fava_nip19::encode(&Nip19::Npub(key)).expect("a public key encodes as npub")
}

fn draft_pubkey(list: &ServerList) -> Option<PublicKey> {
    serde_json::to_value(list.event_builder())
        .ok()?
        .get("pubkey")?
        .as_str()
        .and_then(|hex| PublicKey::from_hex(hex).ok())
}

fn truncate_columns(text: &str, max_columns: usize) -> String {
    let total: usize = text
        .chars()
        .map(|character| character.width().unwrap_or(0))
        .sum();
    if total <= max_columns {
        return text.to_owned();
    }
    let limit = max_columns.saturating_sub(1);
    let mut output = String::new();
    let mut used = 0;
    for character in text.chars() {
        let width = character.width().unwrap_or(0);
        if used + width > limit {
            break;
        }
        output.push(character);
        used += width;
    }
    output.push('…');
    output
}

fn render_chip(view: &ServerListView<'_>) -> Vec<Span<'static>> {
    let short_npub = view.key.map(|key| short_id(&npub(key)));
    match view.list {
        None => {
            let label = short_npub.unwrap_or_else(|| "servers".to_owned());
            vec![bold("◌", AMBER), styled(format!(" {label}"), FG)]
        }
        Some(list) => {
            let servers = list.servers();
            match servers.as_slice() {
                [] => vec![bold("●", GREEN), styled(" 0 servers", FG)],
                [only] => {
                    let host = truncate_columns(&server_host(only), CHIP_HOST_MAX);
                    vec![bold("●", GREEN), styled(format!(" {host}"), FG)]
                }
                [first, rest @ ..] => {
                    let host = truncate_columns(&server_host(first), CHIP_HOST_MAX);
                    vec![
                        bold("●", GREEN),
                        styled(format!(" {host}"), FG),
                        styled(format!(" +{}", rest.len()), DIM),
                    ]
                }
            }
        }
    }
}

fn render_summary(view: &ServerListView<'_>) -> Vec<Span<'static>> {
    let prefix = if view.dropped { "dropped, " } else { "" };
    let who = view
        .key
        .map(|key| short_id(&npub(key)))
        .unwrap_or_else(|| "server list".to_owned());
    match view.list {
        None => vec![Span::raw(format!("{prefix}{who}, no server list received"))],
        Some(list) => {
            let servers = list.servers();
            let summary = match servers.as_slice() {
                [] => format!("{prefix}{who}, 0 servers"),
                [only] => format!("{prefix}{who}, 1 server ({})", server_host(only)),
                [first, rest @ ..] => format!(
                    "{prefix}{who}, {} ({} +{})",
                    count(servers.len(), "server"),
                    server_host(first),
                    rest.len()
                ),
            };
            vec![Span::raw(summary)]
        }
    }
}

fn render_lines(
    view: &ServerListView<'_>,
    focus: Option<usize>,
    width: usize,
) -> Vec<Line<'static>> {
    let selection = Selection(focus);
    let full_npub = view.key.map(npub);
    let short_npub = full_npub.as_deref().map(short_id);

    let (badge_word, badge_colour) = if view.dropped {
        ("dropped", DIM)
    } else if view.list.is_some() {
        ("servers", GREEN)
    } else {
        ("waiting", AMBER)
    };

    let mut title_left = vec![
        selection.margin(0, " "),
        badge(badge_word, badge_colour),
        Span::raw("  "),
        bold("Blossom servers", FG),
    ];
    if let Some(list) = view.list {
        title_left.push(styled(
            format!("  {}", count(list.servers().len(), "server")),
            DIM,
        ));
    }

    let title_right = match &short_npub {
        Some(short) => vec![styled(short.clone(), DIM), Span::raw(" ")],
        None => Vec::new(),
    };

    let mut lines = vec![row(
        title_left,
        title_right,
        width,
        selection.background(0, BAR),
    )];

    lines.push(blank(width));
    if let Some(full_npub) = full_npub {
        lines.push(row(
            vec![
                styled(format!("  {}  ", pad("npub", 6)), DIM),
                styled(full_npub, FG),
            ],
            Vec::new(),
            width,
            BG,
        ));
        lines.push(blank(width));
    }

    match view.list {
        None => {
            lines.push(row(
                vec![styled("  waiting for kind 10063 server list", DIM)],
                Vec::new(),
                width,
                BG,
            ));
        }
        Some(list) => {
            let servers = list.servers();
            if servers.is_empty() {
                lines.push(row(
                    vec![styled("  no Blossom servers listed", DIM)],
                    Vec::new(),
                    width,
                    BG,
                ));
            } else {
                for (index, server) in servers.iter().enumerate() {
                    let mut spans = vec![
                        styled(format!("  #{:<2} ", index + 1), DIM),
                        styled(server.as_str().to_owned(), BLUE),
                    ];
                    if index == 0 {
                        spans.push(styled("  primary", GREEN));
                    }
                    lines.push(row(spans, Vec::new(), width, BG));
                }
            }
        }
    }
    lines.push(blank(width));

    lines
}

/// Builds a detached `PresentationWidget` card for a kind-10063 server list snapshot.
pub(crate) fn detached_card(key: Option<PublicKey>, list: Option<&ServerList>) -> Card {
    let mut lines = Vec::new();
    match list {
        None => {
            lines.push(Line::raw("Blossom servers · waiting"));
            if let Some(key) = key {
                lines.push(Line::from(vec![
                    styled("npub  ", DIM),
                    styled(short_id(&npub(key)), FG),
                ]));
            }
            lines.push(Line::from(styled(
                "Waiting for kind 10063 server list",
                AMBER,
            )));
        }
        Some(list) => {
            let servers = list.servers();
            lines.push(Line::raw(format!(
                "Blossom servers · {}",
                count(servers.len(), "server")
            )));
            if let Some(key) = key.or_else(|| draft_pubkey(list)) {
                lines.push(Line::from(vec![
                    styled("npub  ", DIM),
                    styled(short_id(&npub(key)), FG),
                ]));
            }
            if servers.is_empty() {
                lines.push(Line::from(styled("No Blossom servers listed", DIM)));
            } else {
                for (index, server) in servers.iter().enumerate() {
                    let mut spans = vec![
                        styled(format!("#{:<2} ", index + 1), DIM),
                        styled(server.as_str().to_owned(), BLUE),
                    ];
                    if index == 0 {
                        spans.push(styled("  primary", GREEN));
                    }
                    lines.push(Line::from(spans));
                }
            }
        }
    }
    Card::new(Text::from(lines))
}

impl Widget for LiveServerListCard {
    type State = ServerListFrame;

    fn state(value: &Value) -> Option<&ServerListFrame> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<ServerListFrame>(),
            _ => None,
        }
    }

    fn kept(&self, _value: &Value) -> Option<Value> {
        let key = self.key;
        let initial = self
            .live
            .upgrade()
            .and_then(|live| live.snapshot().as_ref().clone());
        let last = Arc::new(Mutex::new(initial));
        let read_live = Weak::clone(&self.live);
        let read_last = Arc::clone(&last);
        let watch_live = Weak::clone(&self.live);
        let view = LiveView::changing(
            move || match read_live.upgrade() {
                Some(live) => {
                    let list = live.snapshot().as_ref().clone();
                    *read_last.lock().unwrap_or_else(PoisonError::into_inner) = list.clone();
                    app(ServerListFrame {
                        key: Some(key),
                        list,
                        dropped: false,
                    })
                }
                None => {
                    let list = read_last
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    app(ServerListFrame {
                        key: Some(key),
                        list,
                        dropped: true,
                    })
                }
            },
            move || match watch_live.upgrade() {
                Some(live) => vec![live.changes()],
                None => Vec::new(),
            },
        );
        Some(Value::Native(Native::Live(view)))
    }

    fn chip(&self, frame: &ServerListFrame, _: Pulse) -> Vec<Span<'static>> {
        render_chip(&ServerListView {
            key: frame.key,
            list: frame.list.as_ref(),
            dropped: frame.dropped,
        })
    }

    fn ends_when_dropped(&self) -> bool {
        true
    }

    fn height(&self, frame: &ServerListFrame, _: usize, width: u16) -> u16 {
        let count = render_lines(
            &ServerListView {
                key: frame.key,
                list: frame.list.as_ref(),
                dropped: frame.dropped,
            },
            None,
            usize::from(width),
        )
        .len();
        u16::try_from(count).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        frame: &ServerListFrame,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(render_lines(
            &ServerListView {
                key: frame.key,
                list: frame.list.as_ref(),
                dropped: frame.dropped,
            },
            focus,
            usize::from(area.width),
        ))
        .render(area, buffer);
    }

    fn rows(&self, _: &ServerListFrame, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![
                Action::new('d', "drop", format!("drop({variable})")),
                Action::new('x', "hide", format!("/hide {variable}")),
            ],
        }]
    }

    fn done(&self, frame: &ServerListFrame) -> bool {
        frame.dropped
    }

    fn summary(&self, frame: &ServerListFrame) -> Vec<Span<'static>> {
        render_summary(&ServerListView {
            key: frame.key,
            list: frame.list.as_ref(),
            dropped: frame.dropped,
        })
    }
}

impl Widget for ServerListCard {
    type State = ServerListObject;

    fn state(value: &Value) -> Option<&ServerListObject> {
        match value {
            Value::Native(Native::App(object)) => {
                object.as_any().downcast_ref::<ServerListObject>()
            }
            _ => None,
        }
    }

    fn chip(&self, draft: &ServerListObject, _: Pulse) -> Vec<Span<'static>> {
        render_chip(&ServerListView {
            key: draft_pubkey(&draft.0),
            list: Some(&draft.0),
            dropped: false,
        })
    }

    fn ends_when_dropped(&self) -> bool {
        false
    }

    fn height(&self, draft: &ServerListObject, _: usize, width: u16) -> u16 {
        let count = render_lines(
            &ServerListView {
                key: draft_pubkey(&draft.0),
                list: Some(&draft.0),
                dropped: false,
            },
            None,
            usize::from(width),
        )
        .len();
        u16::try_from(count).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        draft: &ServerListObject,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(render_lines(
            &ServerListView {
                key: draft_pubkey(&draft.0),
                list: Some(&draft.0),
                dropped: false,
            },
            focus,
            usize::from(area.width),
        ))
        .render(area, buffer);
    }

    fn rows(&self, _: &ServerListObject, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![Action::new('x', "hide", format!("/hide {variable}"))],
        }]
    }

    fn done(&self, _: &ServerListObject) -> bool {
        false
    }

    fn summary(&self, draft: &ServerListObject) -> Vec<Span<'static>> {
        render_summary(&ServerListView {
            key: draft_pubkey(&draft.0),
            list: Some(&draft.0),
            dropped: false,
        })
    }

    fn changes(&self, _: &ServerListObject) -> Vec<Changes> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn alice_key() -> PublicKey {
        PublicKey::from_byte_array([0x11; 32])
    }

    fn pulse() -> Pulse {
        Pulse::new(Duration::ZERO)
    }

    fn chip_text(spans: Vec<Span<'static>>) -> String {
        spans
            .into_iter()
            .map(|span| span.content.into_owned())
            .collect()
    }

    fn summary_text(spans: Vec<Span<'static>>) -> String {
        spans
            .into_iter()
            .map(|span| span.content.into_owned())
            .collect()
    }

    fn render_buffer<W: Widget>(widget: &W, state: &W::State, width: u16) -> Vec<String> {
        let height = widget.height(state, 0, width);
        let area = Rect::new(0, 0, width, height);
        let mut buffer = Buffer::empty(area);
        widget.draw(state, pulse(), 0, None, area, &mut buffer);
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn live_server_list_card_transitions_waiting_loaded_and_dropped_with_weak_ref() {
        let key = alice_key();
        let source = fava_live::Value::new(None::<ServerList>);
        let live = Arc::new(source.live());
        let card = LiveServerListCard::new(key, Arc::downgrade(&live));
        assert!(card.ends_when_dropped());

        let Value::Native(Native::Live(kept)) = card.kept(&Value::Null).expect("kept view") else {
            panic!("kept must return LiveView");
        };

        // Waiting state
        let frame_val = kept.read();
        let frame = LiveServerListCard::state(&frame_val).unwrap();
        assert!(!card.done(frame));
        let chip = chip_text(card.chip(frame, pulse()));
        assert!(chip.starts_with("◌ npub1"), "{chip}");
        let lines = render_buffer(&card, frame, 80).join("\n");
        assert!(lines.contains("WAITING"), "{lines}");
        assert!(
            lines.contains("waiting for kind 10063 server list"),
            "{lines}"
        );

        // Loaded with two servers
        let primary = ServerUrl::parse("https://blossom.primal.net").unwrap();
        let backup = ServerUrl::parse("https://cdn.satellite.earth").unwrap();
        let list = ServerList::new().add_server(&primary).add_server(&backup);
        source.set(Some(list)).unwrap();

        let frame_val = kept.read();
        let frame = LiveServerListCard::state(&frame_val).unwrap();
        assert!(!card.done(frame));
        assert_eq!(
            chip_text(card.chip(frame, pulse())),
            "● blossom.primal.net +1"
        );
        let lines = render_buffer(&card, frame, 90).join("\n");
        assert!(lines.contains("SERVERS"), "{lines}");
        assert!(
            lines.contains("#1  https://blossom.primal.net  primary"),
            "{lines}"
        );
        assert!(lines.contains("#2  https://cdn.satellite.earth"), "{lines}");

        // Actions
        let rows = card.rows(frame, "$servers");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].actions[0].key, 'd');
        assert_eq!(rows[0].actions[0].line, "drop($servers)");
        assert_eq!(rows[0].actions[1].key, 'x');
        assert_eq!(rows[0].actions[1].line, "/hide $servers");

        // Dropping the live handle ends the widget without the card keeping it alive
        drop(live);
        let frame_val = kept.read();
        let frame = LiveServerListCard::state(&frame_val).unwrap();
        assert!(card.done(frame));
        let summary = summary_text(card.summary(frame));
        assert!(summary.contains("dropped,"), "{summary}");
        assert!(summary.contains("2 servers"), "{summary}");
        assert!(kept.changes().is_empty());
    }

    #[test]
    fn static_server_list_card_renders_empty_and_populated_lists() {
        let empty = ServerListObject(ServerList::new());
        assert_eq!(
            chip_text(ServerListCard.chip(&empty, pulse())),
            "● 0 servers"
        );
        assert!(!ServerListCard.ends_when_dropped());
        assert!(!ServerListCard.done(&empty));
        let lines = render_buffer(&ServerListCard, &empty, 80).join("\n");
        assert!(lines.contains("no Blossom servers listed"), "{lines}");

        let one = ServerUrl::parse("http://127.0.0.1:8080/").unwrap();
        let populated = ServerListObject(ServerList::new().add_server(&one));
        assert_eq!(
            chip_text(ServerListCard.chip(&populated, pulse())),
            "● 127.0.0.1:8080"
        );
        let lines = render_buffer(&ServerListCard, &populated, 80).join("\n");
        assert!(
            lines.contains("#1  http://127.0.0.1:8080/  primary"),
            "{lines}"
        );
    }
}
