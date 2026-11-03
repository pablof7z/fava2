//! The widgets of a live `RelayMap` and of a `Relay` (A86), in the publication card's visual
//! language. The pool card has a row per relay, whose action reads that relay so it gets its own
//! card; the relay card shows the connection, the NIP-11 document and the REQs on the wire.
//! Neither ends: the pool and its relays live as long as fava, so each stays on the status bar
//! until taken off. A chip is the connection's dot with its counts (A89).

use std::sync::Arc;

use fava_live::Changes;
use fava_primitives::RelayUrl;
use fava_relay::{Connection, Relay, RelaySubscription, ReqState};
use fava_relay_pools::RelayMap;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::bindings::card::{
    AMBER, BAR, BG, DIM, FG, GREEN, RED, Selection, badge, blank, bold, host, pad, row, styled,
    tab_bar,
};
use crate::value::{Native, Value, relay_changes};
use crate::widget::{Action, Pulse, Row, Widget};

/// A relay's connection state, as `Relay::connection` and `Relay::connect_error` say.
enum Link {
    Disconnected,
    Connecting,
    Connected,
    /// The last attempt failed with this error, if the transport gave one.
    Retrying(Option<String>),
}

impl Link {
    fn of(relay: &Relay) -> Self {
        match *relay.connection().snapshot() {
            Connection::Disconnected => Self::Disconnected,
            Connection::Connecting => Self::Connecting,
            Connection::Connected => Self::Connected,
            Connection::Retrying => Self::Retrying(
                relay
                    .connect_error()
                    .snapshot()
                    .as_ref()
                    .as_ref()
                    .map(ToString::to_string),
            ),
        }
    }

    /// The mark, word and colour of the state; the chip's counts use the same marks and colours.
    fn look(&self) -> (&'static str, &'static str, Color) {
        match self {
            Self::Connected => ("●", "connected", GREEN),
            Self::Connecting => ("◌", "connecting", AMBER),
            Self::Retrying(_) => ("✕", "retrying", RED),
            Self::Disconnected => ("○", "disconnected", DIM),
        }
    }
}

fn reqs(count: usize) -> String {
    if count == 1 {
        "1 REQ".to_owned()
    } else {
        format!("{count} REQs")
    }
}

/// The variable that holds the pool's relay for `url`: `$relay_` and the host with every
/// character a name cannot hold turned into `_`. It is a variable so the relay gets a chip on the
/// status bar.
fn relay_variable(url: &RelayUrl) -> String {
    let host: String = host(url)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!("$relay_{host}")
}

/// The line that reads the pool's relay for `url` into its variable, so it gets a chip and a card
/// of its own.
pub(crate) fn open_line(url: &RelayUrl) -> String {
    let variable = relay_variable(url);
    format!("{variable} = $fava.relays().relay(\"{url}\")")
}

/// The terminal instruction that collapses the card of `variable` to its chip.
fn hide(variable: &str) -> Action {
    Action::new('x', "hide", format!("/hide {variable}"))
}

/// Draws a pool's relays.
pub(crate) struct PoolCard;

/// A pool's counts: relays by connection state, and REQs on every wire.
struct PoolCounts {
    relays: usize,
    connected: usize,
    connecting: usize,
    retrying: usize,
    disconnected: usize,
    requests: usize,
}

fn pool_counts(relays: &RelayMap) -> PoolCounts {
    let mut counts = PoolCounts {
        relays: relays.len(),
        connected: 0,
        connecting: 0,
        retrying: 0,
        disconnected: 0,
        requests: 0,
    };
    for relay in relays.values() {
        match Link::of(relay) {
            Link::Connected => counts.connected += 1,
            Link::Connecting => counts.connecting += 1,
            Link::Retrying(_) => counts.retrying += 1,
            Link::Disconnected => counts.disconnected += 1,
        }
        counts.requests += relay.subscriptions().snapshot().len();
    }
    counts
}

impl PoolCard {
    /// The pool's colour: how many relays are connected and how many are retrying.
    fn colour(counts: &PoolCounts) -> Color {
        if counts.retrying > 0 && counts.connected == 0 {
            RED
        } else if counts.retrying > 0 {
            AMBER
        } else if counts.connected > 0 {
            GREEN
        } else {
            DIM
        }
    }

    fn lines(relays: &RelayMap, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let counts = pool_counts(relays);
        let colour = Self::colour(&counts);
        let count = counts.relays;
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge(
                    &format!("{} of {count} connected", counts.connected),
                    colour,
                ),
                Span::raw("  "),
                bold("Relay pool", FG),
                styled(
                    format!(
                        "  {count} relay{} · {} connecting · {} retrying · {} disconnected",
                        if count == 1 { "" } else { "s" },
                        counts.connecting,
                        counts.retrying,
                        counts.disconnected
                    ),
                    DIM,
                ),
            ],
            vec![styled(reqs(counts.requests), DIM), Span::raw(" ")],
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));
        if relays.is_empty() {
            lines.push(row(
                vec![styled("  no relays yet", DIM)],
                Vec::new(),
                width,
                BG,
            ));
        }
        let column = relays
            .keys()
            .map(|url| host(url).chars().count())
            .max()
            .unwrap_or(0)
            + 3;
        for (index, (url, relay)) in relays.iter().enumerate() {
            let index = index + 1;
            let link = Link::of(relay);
            let (mark, word, colour) = link.look();
            let mut left = vec![
                selection.margin(index, "  "),
                styled(mark, colour),
                Span::raw(" "),
                styled(pad(&host(url), column), FG),
                bold(pad(word, 15), colour),
                styled(pad(&reqs(relay.subscriptions().snapshot().len()), 9), DIM),
            ];
            if let Link::Retrying(Some(error)) = link {
                left.push(styled(error, DIM));
            }
            lines.push(row(
                left,
                Vec::new(),
                width,
                selection.background(index, BG),
            ));
        }
        lines.push(blank(width));
        lines
    }
}

impl Widget for PoolCard {
    type State = Arc<RelayMap>;

    fn state(value: &Value) -> Option<&Arc<RelayMap>> {
        match value {
            Value::Native(Native::RelayMap(relays)) => Some(relays),
            _ => None,
        }
    }

    /// The count of relays in each connection state, each after its mark: `● 3 ◌ 1 ✕ 1 ○ 2`
    /// (connected, connecting, retrying, disconnected), in the card's colours. A state with no relay is
    /// left out; an empty pool reads `no relays`.
    fn chip(&self, relays: &Arc<RelayMap>, _: Pulse) -> Vec<Span<'static>> {
        let counts = pool_counts(relays);
        let mut spans = Vec::new();
        for (count, link) in [
            (counts.connected, Link::Connected),
            (counts.connecting, Link::Connecting),
            (counts.retrying, Link::Retrying(None)),
            (counts.disconnected, Link::Disconnected),
        ] {
            if count == 0 {
                continue;
            }
            let (mark, _, colour) = link.look();
            if !spans.is_empty() {
                spans.push(Span::raw(" "));
            }
            spans.push(bold(mark, colour));
            spans.push(styled(format!(" {count}"), FG));
        }
        if spans.is_empty() {
            spans.push(styled("no relays", DIM));
        }
        spans
    }

    fn height(&self, relays: &Arc<RelayMap>, _: usize, width: u16) -> u16 {
        let lines = Self::lines(relays, None, usize::from(width)).len();
        u16::try_from(lines).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        relays: &Arc<RelayMap>,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Self::lines(relays, focus, usize::from(area.width))).render(area, buffer);
    }

    /// The title bar, then a row per relay, whose `o open` reads that relay for its own card.
    /// Every row offers `x hide`, since the pool never ends.
    fn rows(&self, relays: &Arc<RelayMap>, variable: &str) -> Vec<Row> {
        let mut rows = vec![Row {
            actions: vec![hide(variable)],
        }];
        rows.extend(relays.keys().map(|url| Row {
            actions: vec![Action::new('o', "open", open_line(url)), hide(variable)],
        }));
        rows
    }

    fn done(&self, _: &Arc<RelayMap>) -> bool {
        false
    }

    fn summary(&self, relays: &Arc<RelayMap>) -> Vec<Span<'static>> {
        let counts = pool_counts(relays);
        let mut text = format!(
            "{} relay{}, {} connected, {} connecting, {} retrying, {} disconnected, {}",
            counts.relays,
            if counts.relays == 1 { "" } else { "s" },
            counts.connected,
            counts.connecting,
            counts.retrying,
            counts.disconnected,
            reqs(counts.requests)
        );
        let failures: Vec<String> = relays
            .iter()
            .filter_map(|(url, relay)| match Link::of(relay) {
                Link::Retrying(Some(error)) => Some(format!("{}: {error}", host(url))),
                _ => None,
            })
            .collect();
        if !failures.is_empty() {
            text.push_str(&format!(" ({})", failures.join("; ")));
        }
        vec![Span::raw(text)]
    }
}

/// Draws one relay.
pub(crate) struct RelayCard;

/// A REQ's mark, word and colour.
fn req_look(subscription: &RelaySubscription) -> (&'static str, &'static str, Color) {
    match subscription.progress.state {
        ReqState::Pending => ("◌", "pending", AMBER),
        ReqState::Active => ("●", "active", GREEN),
        ReqState::Closed(_) => ("✕", "closed", RED),
    }
}

/// A NIP-11 field as one line of text: a string as it is, a list of plain values joined by
/// commas, an object as `key value` pairs, anything else as JSON.
fn field_text(value: &serde_json::Value) -> String {
    fn plain(value: &serde_json::Value) -> String {
        match value {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }
    match value {
        serde_json::Value::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        serde_json::Value::Object(members) => members
            .iter()
            .map(|(key, value)| format!("{key} {}", plain(value)))
            .collect::<Vec<_>>()
            .join(" · "),
        other => plain(other),
    }
}

/// The NIP-11 fields the card shows, in this order, with the label each gets.
const NIP11_FIELDS: [(&str, &str); 8] = [
    ("name", "name"),
    ("description", "description"),
    ("pubkey", "pubkey"),
    ("contact", "contact"),
    ("software", "software"),
    ("version", "version"),
    ("supported_nips", "NIPs"),
    ("limitation", "limits"),
];

/// The relay card's tabs. The end state adds `REQs`, with the events arriving through each REQ,
/// between these two.
const TABS: [&str; 2] = ["Overview", "NIP-11"];

impl RelayCard {
    fn lines(relay: &Relay, tab: usize, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let link = Link::of(relay);
        let (_, word, colour) = link.look();
        let subscriptions = relay.subscriptions().snapshot();
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge(word, colour),
                Span::raw("  "),
                bold("Relay", FG),
                styled(format!("  {}", relay.url()), DIM),
            ],
            vec![styled(reqs(subscriptions.len()), DIM), Span::raw(" ")],
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));
        if let Link::Retrying(Some(error)) = &link {
            lines.push(row(
                vec![styled(
                    format!("  ✕ last connection attempt failed: {error}"),
                    RED,
                )],
                Vec::new(),
                width,
                BG,
            ));
            lines.push(blank(width));
        }
        lines.push(tab_bar(&TABS, tab, width));
        lines.push(blank(width));
        if tab == 1 {
            Self::nip11_lines(relay, width, &mut lines);
            lines.push(blank(width));
            return lines;
        }
        lines.push(row(
            vec![
                bold("  REQs", FG),
                styled(format!("  {} on the wire", subscriptions.len()), DIM),
            ],
            Vec::new(),
            width,
            BG,
        ));
        let column = subscriptions
            .iter()
            .map(|subscription| subscription.id.chars().count())
            .max()
            .unwrap_or(0)
            + 2;
        for subscription in subscriptions.iter() {
            let (mark, word, colour) = req_look(subscription);
            let eose = if subscription.progress.eose {
                styled("EOSE ✓   ", GREEN)
            } else {
                styled("no EOSE  ", DIM)
            };
            let mut left = vec![
                Span::raw("  "),
                styled(mark, colour),
                Span::raw(" "),
                styled(pad(&subscription.id, column), FG),
                bold(pad(word, 9), colour),
                eose,
                styled(
                    pad(
                        &format!(
                            "{} holder{}",
                            subscription.holders,
                            if subscription.holders == 1 { "" } else { "s" }
                        ),
                        11,
                    ),
                    DIM,
                ),
            ];
            if let ReqState::Closed(message) = &subscription.progress.state {
                left.push(styled(format!("{message}  "), RED));
            }
            left.push(styled(
                serde_json::to_string(&subscription.filters).expect("filters serialize"),
                DIM,
            ));
            lines.push(row(left, Vec::new(), width, BG));
        }
        lines.push(blank(width));
        lines
    }

    /// The NIP-11 tab: the fields of the relay's document.
    fn nip11_lines(relay: &Relay, width: usize, lines: &mut Vec<Line<'static>>) {
        match relay.nip11().snapshot().as_ref() {
            None => lines.push(row(
                vec![styled("  ◌ fetching the document", DIM)],
                Vec::new(),
                width,
                BG,
            )),
            Some(Err(reason)) => lines.push(row(
                vec![styled(format!("  ✕ no document: {reason}"), RED)],
                Vec::new(),
                width,
                BG,
            )),
            Some(Ok(document)) => {
                for (field, label) in NIP11_FIELDS {
                    let Some(value) = document.fields.get(field) else {
                        continue;
                    };
                    lines.push(row(
                        vec![
                            styled(format!("  {}", pad(label, 13)), DIM),
                            styled(field_text(value), FG),
                        ],
                        Vec::new(),
                        width,
                        BG,
                    ));
                }
            }
        }
    }
}

impl Widget for RelayCard {
    type State = Relay;

    fn state(value: &Value) -> Option<&Relay> {
        match value {
            Value::Native(Native::Relay(relay)) => Some(relay),
            _ => None,
        }
    }

    /// The connection's mark, the host and the REQs on the wire as `⇄N`: `●` connected, `◌`
    /// connecting, `✕` retrying, `○` disconnected.
    fn chip(&self, relay: &Relay, _: Pulse) -> Vec<Span<'static>> {
        let (mark, _, colour) = Link::of(relay).look();
        vec![
            bold(mark, colour),
            styled(format!(" {} ", host(relay.url())), FG),
            styled(format!("⇄{}", relay.subscriptions().snapshot().len()), DIM),
        ]
    }

    fn tabs(&self) -> &'static [&'static str] {
        &TABS
    }

    fn height(&self, relay: &Relay, tab: usize, width: u16) -> u16 {
        let lines = Self::lines(relay, tab, None, usize::from(width)).len();
        u16::try_from(lines).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        relay: &Relay,
        _: Pulse,
        tab: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Self::lines(relay, tab, focus, usize::from(area.width)))
            .render(area, buffer);
    }

    /// The title bar, offering `x hide`: a relay never ends, and fava offers no operation on
    /// a relay's REQs by id.
    fn rows(&self, _: &Relay, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![hide(variable)],
        }]
    }

    fn done(&self, _: &Relay) -> bool {
        false
    }

    fn summary(&self, relay: &Relay) -> Vec<Span<'static>> {
        let requests = reqs(relay.subscriptions().snapshot().len());
        let text = match Link::of(relay) {
            Link::Connected => format!("{} connected, {requests}", relay.url()),
            Link::Connecting => format!("{} connecting, {requests}", relay.url()),
            Link::Retrying(Some(error)) => format!(
                "{} retrying (last attempt failed: {error}), {requests}",
                relay.url()
            ),
            Link::Retrying(None) => format!("{} retrying, {requests}", relay.url()),
            Link::Disconnected => format!("{} disconnected, {requests}", relay.url()),
        };
        vec![Span::raw(text)]
    }

    /// What a `Relay` wakes `wait!` on, and its NIP-11 document, which only the card asks for:
    /// the engine asks the card for these when a line's value is a `Relay`, and that first
    /// `Relay::nip11` call starts the fetch.
    fn changes(&self, relay: &Relay) -> Vec<Changes> {
        let mut changes = relay_changes(relay);
        changes.push(relay.nip11().changes());
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_relay_is_a_line_that_reads_it_from_the_pool_into_a_variable() {
        let url: RelayUrl = "wss://relay.example".parse().unwrap();
        assert_eq!(
            open_line(&url),
            format!("$relay_relay_example = $fava.relays().relay(\"{url}\")")
        );
        let local: RelayUrl = "ws://127.0.0.1:7000".parse().unwrap();
        assert_eq!(relay_variable(&local), "$relay_127_0_0_1_7000");
    }

    #[test]
    fn a_nip11_field_reads_as_one_line() {
        let fields = serde_json::json!({
            "supported_nips": [1, 11, 42],
            "limitation": { "max_subscriptions": 20, "auth_required": false },
            "name": "relay",
        });
        assert_eq!(field_text(&fields["supported_nips"]), "1, 11, 42");
        assert_eq!(
            field_text(&fields["limitation"]),
            "auth_required false · max_subscriptions 20"
        );
        assert_eq!(field_text(&fields["name"]), "relay");
    }
}
