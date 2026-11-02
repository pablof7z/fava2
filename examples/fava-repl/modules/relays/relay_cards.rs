//! The widgets of a live `RelayMap` and of a `Relay` (A86), in the publication card's visual
//! language. The pool card has a row per relay, whose action reads that relay so it gets its own
//! card; the relay card shows the connection, the NIP-11 document and the REQs on the wire.
//! Neither ends: the pool and its relays live as long as fava, so each stays on the status bar
//! until taken off. A chip is the connection's dot with its counts (A89).

use std::sync::Arc;

use fava_live::Changes;
use fava_primitives::{PublicKey, RelayUrl};
use fava_relay::{Relay, RelaySubscription, ReqState};
use fava_relay_pools::RelayMap;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::bindings::card::{
    AMBER, BAR, BG, DIM, FG, GREEN, RED, Selection, badge, blank, bold, host, pad, row, short_id,
    styled, tab_bar,
};
use crate::value::{Native, Value, relay_changes};
use crate::widget::{Action, Pulse, Row, Widget};

/// Whether a relay's transport session is open, as `Relay::connected` and
/// `Relay::connect_error` say.
enum Link {
    Connected,
    /// Not connected, and the last connection attempt failed with this error.
    Failed(String),
    /// Not connected, and no attempt failed since the last one that succeeded, if any was made.
    Idle,
}

impl Link {
    fn of(relay: &Relay) -> Self {
        if *relay.connected().snapshot() {
            return Self::Connected;
        }
        match relay.connect_error().snapshot().as_ref() {
            Some(error) => Self::Failed(error.to_string()),
            None => Self::Idle,
        }
    }

    /// The mark, word and colour of the state.
    fn look(&self) -> (&'static str, &'static str, Color) {
        match self {
            Self::Connected => ("●", "connected", GREEN),
            Self::Failed(_) => ("✕", "failed", RED),
            Self::Idle => ("◌", "not connected", DIM),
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

/// The variable that holds the pool's relay for `url` and `account`: `$relay_` and the host with
/// every character a name cannot hold turned into `_`, and the first eight characters of the
/// account's key when there is one. It is a variable so the relay gets a chip on the status bar.
fn relay_variable(url: &RelayUrl, account: Option<&PublicKey>) -> String {
    let host: String = host(url)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    match account {
        Some(key) => format!("$relay_{host}_{}", &key.to_hex()[..8]),
        None => format!("$relay_{host}"),
    }
}

/// The line that reads the pool's relay for `url` and `account` into its variable, so it gets a
/// chip and a card of its own.
pub(crate) fn open_line(url: &RelayUrl, account: Option<&PublicKey>) -> String {
    let variable = relay_variable(url, account);
    let account = account.map_or_else(|| "null".to_owned(), |key| format!("\"{}\"", key.to_hex()));
    format!("{variable} = $fava.relays().relay(\"{url}\", {account})")
}

/// The terminal instruction that collapses the card of `variable` to its chip.
fn hide(variable: &str) -> Action {
    Action::new('x', "hide", format!("/hide {variable}"))
}

/// Draws a pool's relays.
pub(crate) struct PoolCard;

/// A pool's counts: relays, connected, failed and REQs on every wire.
fn pool_counts(relays: &RelayMap) -> (usize, usize, usize, usize) {
    let mut connected = 0;
    let mut failed = 0;
    let mut requests = 0;
    for relay in relays.values() {
        match Link::of(relay) {
            Link::Connected => connected += 1,
            Link::Failed(_) => failed += 1,
            Link::Idle => {}
        }
        requests += relay.subscriptions().snapshot().len();
    }
    (relays.len(), connected, failed, requests)
}

impl PoolCard {
    /// The pool's colour: how many relays are connected and how many failed.
    fn colour(connected: usize, failed: usize) -> Color {
        if failed > 0 && connected == 0 {
            RED
        } else if failed > 0 {
            AMBER
        } else if connected > 0 {
            GREEN
        } else {
            DIM
        }
    }

    fn lines(relays: &RelayMap, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let (count, connected, failed, requests) = pool_counts(relays);
        let colour = Self::colour(connected, failed);
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge(&format!("{connected} of {count} connected"), colour),
                Span::raw("  "),
                bold("Relay pool", FG),
                styled(
                    format!(
                        "  {count} relay{} · {failed} failed",
                        if count == 1 { "" } else { "s" }
                    ),
                    DIM,
                ),
            ],
            vec![styled(reqs(requests), DIM), Span::raw(" ")],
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
            .map(|(url, _)| host(url).chars().count())
            .max()
            .unwrap_or(0)
            + 3;
        for (index, ((url, account), relay)) in relays.iter().enumerate() {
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
            if let Some(account) = account {
                left.push(styled(format!("as {}  ", short_id(&account.to_hex())), DIM));
            }
            if let Link::Failed(error) = link {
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

    /// `connected/relays` and a dot: green when some are connected and none failed, amber when
    /// some failed, red when some failed and none is connected, dim otherwise.
    fn chip(&self, relays: &Arc<RelayMap>, _: Pulse) -> Vec<Span<'static>> {
        let (count, connected, failed, _) = pool_counts(relays);
        vec![
            styled(format!("{connected}/{count} "), FG),
            bold("●", Self::colour(connected, failed)),
        ]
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
        rows.extend(relays.keys().map(|(url, account)| Row {
            actions: vec![
                Action::new('o', "open", open_line(url, account.as_ref())),
                hide(variable),
            ],
        }));
        rows
    }

    fn done(&self, _: &Arc<RelayMap>) -> bool {
        false
    }

    fn summary(&self, relays: &Arc<RelayMap>) -> Vec<Span<'static>> {
        let (count, connected, failed, requests) = pool_counts(relays);
        let mut text = format!(
            "{count} relay{}, {connected} connected, {failed} failed, {}",
            if count == 1 { "" } else { "s" },
            reqs(requests)
        );
        let failures: Vec<String> = relays
            .iter()
            .filter_map(|((url, _), relay)| match Link::of(relay) {
                Link::Failed(error) => Some(format!("{}: {error}", host(url))),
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
        if let Link::Failed(error) = &link {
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

    /// The connection's dot, the host and the REQs on the wire as `⇄N`: `●` connected, `✕`
    /// the last attempt failed, `○` not connected.
    fn chip(&self, relay: &Relay, _: Pulse) -> Vec<Span<'static>> {
        let (mark, colour) = match Link::of(relay) {
            Link::Connected => ("●", GREEN),
            Link::Failed(_) => ("✕", RED),
            Link::Idle => ("○", DIM),
        };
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
            Link::Failed(error) => format!(
                "{} not connected (last attempt failed: {error}), {requests}",
                relay.url()
            ),
            Link::Idle => format!("{} not connected, {requests}", relay.url()),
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
            open_line(&url, None),
            format!("$relay_relay_example = $fava.relays().relay(\"{url}\", null)")
        );
        let local: RelayUrl = "ws://127.0.0.1:7000".parse().unwrap();
        assert_eq!(relay_variable(&local, None), "$relay_127_0_0_1_7000");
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
