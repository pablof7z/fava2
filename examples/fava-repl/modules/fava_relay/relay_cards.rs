//! The widgets of a live `RelayList` and of a `Relay` (A86), in the publication card's visual
//! language. The pool card has a row per relay, whose action reads that relay so it gets its own
//! card; the relay card shows the connection, authentication state, NIP-11 document and the REQs
//! on the wire.
//! Neither ends: the pool and its relays live as long as fava, so each stays on the status bar
//! until taken off. A chip is the connection's dot with its counts (A89).

use std::sync::Arc;

use fava_live::Changes;
use fava_primitives::RelayUrl;
use fava_relay::{Connection, Relay, RelayAuthState, RelaySubscription, ReqState};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use crate::bindings::card::{
    AMBER, BAR, BG, BLUE, DIM, FG, GREEN, RED, Selection, badge, blank, bold, host, pad, row,
    styled, tab_bar,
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

/// Badge label and colour for non-`Unauthenticated` socket states.
fn auth_badge(state: &RelayAuthState) -> Option<(String, Color)> {
    match state {
        RelayAuthState::Unauthenticated => None,
        RelayAuthState::Requested => Some(("auth requested".to_owned(), AMBER)),
        RelayAuthState::Authenticating(pubkey) => {
            Some((format!("authenticating {}", &pubkey.to_hex()[..8]), AMBER))
        }
        RelayAuthState::Authenticated(pubkey) => {
            Some((format!("auth {}", &pubkey.to_hex()[..8]), BLUE))
        }
        RelayAuthState::Rejected(_) => Some(("auth rejected".to_owned(), RED)),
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
    format!("{variable} = $fava.pool().relay(\"{url}\")")
}

/// The line that opens a specific pooled relay socket, passing its account when attributed.
fn open_line_for(relay: &Relay) -> String {
    match &*relay.authentication().snapshot() {
        RelayAuthState::Authenticating(pubkey) | RelayAuthState::Authenticated(pubkey) => {
            let hex = pubkey.to_hex();
            let variable = format!("{}_{}", relay_variable(relay.url()), &hex[..8]);
            format!(
                "{variable} = $fava.pool().relay(\"{}\", \"{hex}\")",
                relay.url()
            )
        }
        _ => open_line(relay.url()),
    }
}

/// The terminal instruction that hides the widget of `variable`.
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

fn pool_counts(relays: &[Relay]) -> PoolCounts {
    let mut counts = PoolCounts {
        relays: relays.len(),
        connected: 0,
        connecting: 0,
        retrying: 0,
        disconnected: 0,
        requests: 0,
    };
    for relay in relays {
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

    fn lines(relays: &[Relay], focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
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
            .iter()
            .map(|relay| host(relay.url()).chars().count())
            .max()
            .unwrap_or(0)
            + 3;
        for (index, relay) in relays.iter().enumerate() {
            let index = index + 1;
            let link = Link::of(relay);
            let (mark, word, colour) = link.look();
            let auth = relay.authentication().snapshot();
            let mut left = vec![
                selection.margin(index, "  "),
                styled(mark, colour),
                Span::raw(" "),
                styled(pad(&host(relay.url()), column), FG),
                bold(pad(word, 15), colour),
            ];
            if let Some((auth_text, auth_colour)) = auth_badge(&auth) {
                left.push(badge(&auth_text, auth_colour));
                left.push(Span::raw("  "));
            }
            left.push(styled(
                pad(&reqs(relay.subscriptions().snapshot().len()), 9),
                DIM,
            ));
            if let RelayAuthState::Rejected(reason) = &*auth
                && !reason.is_empty()
            {
                left.push(styled(reason.clone(), RED));
                left.push(Span::raw("  "));
            }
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
    type State = Arc<[Relay]>;

    fn state(value: &Value) -> Option<&Arc<[Relay]>> {
        match value {
            Value::Native(Native::RelayList(relays)) => Some(relays),
            _ => None,
        }
    }

    /// The count of relays in each connection state, each after its mark: `● 3 ◌ 1 ✕ 1 ○ 2`
    /// (connected, connecting, retrying, disconnected), in the card's colours. A state with no relay is
    /// left out; an empty pool reads `no relays`.
    fn chip(&self, relays: &Arc<[Relay]>, _: Pulse) -> Vec<Span<'static>> {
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

    fn height(&self, relays: &Arc<[Relay]>, _: usize, width: u16) -> u16 {
        let lines = Self::lines(relays, None, usize::from(width)).len();
        u16::try_from(lines).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        relays: &Arc<[Relay]>,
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
    fn rows(&self, relays: &Arc<[Relay]>, variable: &str) -> Vec<Row> {
        let mut rows = vec![Row {
            actions: vec![hide(variable)],
        }];
        rows.extend(relays.iter().map(|relay| Row {
            actions: vec![
                Action::new('o', "open", open_line_for(relay)),
                hide(variable),
            ],
        }));
        rows
    }

    fn done(&self, _: &Arc<[Relay]>) -> bool {
        false
    }

    fn summary(&self, relays: &Arc<[Relay]>) -> Vec<Span<'static>> {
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
            .filter_map(|relay| match Link::of(relay) {
                Link::Retrying(Some(error)) => Some(format!("{}: {error}", host(relay.url()))),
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
        let auth = relay.authentication().snapshot();
        let subscriptions = relay.subscriptions().snapshot();
        let mut header_left = vec![selection.margin(0, " "), badge(word, colour)];
        if let Some((auth_text, auth_colour)) = auth_badge(&auth) {
            header_left.push(Span::raw(" "));
            header_left.push(badge(&auth_text, auth_colour));
        }
        header_left.extend([
            Span::raw("  "),
            bold("Relay", FG),
            styled(format!("  {}", relay.url()), DIM),
        ]);
        let mut lines = vec![row(
            header_left,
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
        if let RelayAuthState::Rejected(reason) = &*auth
            && !reason.is_empty()
        {
            lines.push(row(
                vec![styled(
                    format!("  ✕ authentication rejected: {reason}"),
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
        let mut text = match Link::of(relay) {
            Link::Connected => format!("{} connected, {requests}", relay.url()),
            Link::Connecting => format!("{} connecting, {requests}", relay.url()),
            Link::Retrying(Some(error)) => format!(
                "{} retrying (last attempt failed: {error}), {requests}",
                relay.url()
            ),
            Link::Retrying(None) => format!("{} retrying, {requests}", relay.url()),
            Link::Disconnected => format!("{} disconnected, {requests}", relay.url()),
        };
        if let Some((auth_text, _)) = auth_badge(&relay.authentication().snapshot()) {
            text.push_str(&format!(", {auth_text}"));
        }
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
    use fava_transport_mock::MockTransport;

    use super::*;

    #[test]
    fn opening_a_relay_is_a_line_that_reads_it_from_the_pool_into_a_variable() {
        let url: RelayUrl = "wss://relay.example".parse().unwrap();
        assert_eq!(
            open_line(&url),
            format!("$relay_relay_example = $fava.pool().relay(\"{url}\")")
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

    fn lines_text(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    fn test_pool(transport: MockTransport) -> fava_relay_pools::FavaRelayPools {
        let input = fava_event_model::EventInput {
            record: Arc::new(|_, _| {}),
            settled: Arc::new(|task| task()),
        };
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport)).build(input)
    }

    #[tokio::test(start_paused = true)]
    async fn pool_card_renders_connecting_retrying_and_connected() {
        let transport = MockTransport::new();
        let url: RelayUrl = "wss://relay.example".parse().unwrap();
        let fixture = transport.relay(&url);
        fixture.stepped(true);
        let pool = test_pool(transport);
        let relay = pool.relay(url, None);
        let mut connection = relay.connection();
        let rendered =
            || lines_text(&PoolCard::lines(&pool.relays().snapshot(), None, 120)).join("\n");
        let _req = relay.request(
            vec![fava_primitives::FilterSnapshot::new()],
            fava_relay::ReqOptions::default(),
        );

        let dial = fixture.next_connect().await;
        let connecting = rendered();
        assert!(connecting.contains("1 connecting"), "{connecting}");
        dial.refuse();

        while *connection.snapshot() != Connection::Retrying {
            connection.changed().await.unwrap();
        }
        let retrying = rendered();
        assert!(retrying.contains("1 retrying"), "{retrying}");
        assert!(retrying.contains("connection refused"), "{retrying}");

        let _session = fixture.next_connect().await.accept();
        while *connection.snapshot() != Connection::Connected {
            connection.changed().await.unwrap();
        }
        let connected = rendered();
        assert!(connected.contains("1 OF 1 CONNECTED"), "{connected}");
    }

    #[tokio::test]
    async fn pool_card_renders_multiple_sockets_per_url_and_auth_badges() {
        let pool = test_pool(MockTransport::new());
        let url: RelayUrl = "wss://relay.example".parse().unwrap();
        let bob = fava_primitives::PublicKey::from_byte_array([0x11; 32]);
        let alice = fava_primitives::PublicKey::from_byte_array([0x22; 32]);

        let first = pool.relay(url.clone(), Some(bob));
        let _req1 = first.request(Vec::new(), fava_relay::ReqOptions::default());
        first.set_authentication_for_test(RelayAuthState::Authenticated(bob));

        let second = pool.relay(url.clone(), Some(alice));
        let _req2 = second.request(Vec::new(), fava_relay::ReqOptions::default());
        second.set_authentication_for_test(RelayAuthState::Rejected("restricted".into()));

        let _third = pool.relay(url.clone(), None);

        let relays = pool.relays().snapshot();
        assert_eq!(relays.len(), 3);

        let rendered = lines_text(&PoolCard::lines(&relays, None, 120));
        let joined = rendered.join("\n");
        let bob_prefix = bob.to_hex()[..8].to_uppercase();
        assert!(
            joined.contains(&format!("AUTH {bob_prefix}")),
            "expected authenticated badge in:\n{joined}"
        );
        assert!(
            joined.contains("AUTH REJECTED"),
            "expected rejected badge in:\n{joined}"
        );
        assert!(
            joined.contains("restricted"),
            "expected rejection reason in:\n{joined}"
        );

        let rows = PoolCard.rows(&relays, "$pool");
        assert_eq!(rows.len(), 4);
        assert!(rows[1].actions[0].line.contains(&bob.to_hex()));
        assert_eq!(rows[3].actions[0].line, open_line(&url));
    }

    #[tokio::test]
    async fn relay_card_renders_auth_badge_in_header_only_when_non_unauthenticated() {
        let pool = test_pool(MockTransport::new());
        let url: RelayUrl = "wss://relay.example".parse().unwrap();
        let bob = fava_primitives::PublicKey::from_byte_array([0xab; 32]);
        let relay = pool.relay(url, Some(bob));

        let unauth = lines_text(&RelayCard::lines(&relay, 0, None, 100)).join("\n");
        assert!(!unauth.contains("AUTH"), "unexpected auth badge:\n{unauth}");

        relay.set_authentication_for_test(RelayAuthState::Requested);
        let requested = lines_text(&RelayCard::lines(&relay, 0, None, 100)).join("\n");
        assert!(
            requested.contains("AUTH REQUESTED"),
            "expected requested badge:\n{requested}"
        );

        relay.set_authentication_for_test(RelayAuthState::Authenticating(bob));
        let authenticating = lines_text(&RelayCard::lines(&relay, 0, None, 100)).join("\n");
        let bob_prefix = bob.to_hex()[..8].to_uppercase();
        assert!(
            authenticating.contains(&format!("AUTHENTICATING {bob_prefix}")),
            "expected authenticating badge:\n{authenticating}"
        );

        relay.set_authentication_for_test(RelayAuthState::Authenticated(bob));
        let authed = lines_text(&RelayCard::lines(&relay, 0, None, 100)).join("\n");
        assert!(
            authed.contains(&format!("AUTH {bob_prefix}")),
            "expected authenticated badge:\n{authed}"
        );

        relay.set_authentication_for_test(RelayAuthState::Rejected("banned".into()));
        let rejected = lines_text(&RelayCard::lines(&relay, 0, None, 100)).join("\n");
        assert!(
            rejected.contains("AUTH REJECTED"),
            "expected rejected badge:\n{rejected}"
        );
        assert!(
            rejected.contains("authentication rejected: banned"),
            "expected rejection detail:\n{rejected}"
        );
    }
}
