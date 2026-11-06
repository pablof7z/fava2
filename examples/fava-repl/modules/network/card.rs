//! The widget of a `Network`: a chip, and a one-row card with a key that flips the switch.

use fava_live::Changes;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use super::NetworkObject;
use crate::bindings::card::{BAR, DIM, FG, GREEN, RED, Selection, badge, bold, row, styled};
use crate::value::{Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

pub(super) struct NetworkCard;

impl NetworkCard {
    fn lines(network: &NetworkObject, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let (word, colour, note) = if network.0.is_online() {
            ("online", GREEN, "connects go through")
        } else {
            ("offline", RED, "every connect fails \"offline\"")
        };
        vec![row(
            vec![
                selection.margin(0, " "),
                badge(word, colour),
                Span::raw("  "),
                bold("Network", FG),
                styled(format!("  {note}"), DIM),
            ],
            Vec::new(),
            width,
            selection.background(0, BAR),
        )]
    }
}

impl Widget for NetworkCard {
    type State = NetworkObject;

    fn state(value: &Value) -> Option<&NetworkObject> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<NetworkObject>(),
            _ => None,
        }
    }

    /// `● online` or `✕ offline`.
    fn chip(&self, network: &NetworkObject, _: Pulse) -> Vec<Span<'static>> {
        if network.0.is_online() {
            vec![bold("●", GREEN), styled(" online", FG)]
        } else {
            vec![bold("✕", RED), styled(" offline", FG)]
        }
    }

    fn height(&self, _: &NetworkObject, _: usize, _: u16) -> u16 {
        1
    }

    fn draw(
        &self,
        network: &NetworkObject,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Self::lines(network, focus, usize::from(area.width))).render(area, buffer);
    }

    /// The title bar offers the switch: `g go offline` or `g go online`.
    fn rows(&self, network: &NetworkObject, variable: &str) -> Vec<Row> {
        let toggle = if network.0.is_online() {
            Action::new('g', "go offline", format!("{variable}.offline()"))
        } else {
            Action::new('g', "go online", format!("{variable}.online()"))
        };
        vec![Row {
            actions: vec![
                toggle,
                Action::new('x', "hide", format!("/hide {variable}")),
            ],
        }]
    }

    fn done(&self, _: &NetworkObject) -> bool {
        false
    }

    fn summary(&self, network: &NetworkObject) -> Vec<Span<'static>> {
        vec![Span::raw(if network.0.is_online() {
            "online"
        } else {
            "offline"
        })]
    }

    fn changes(&self, network: &NetworkObject) -> Vec<Changes> {
        vec![network.0.online_live().changes()]
    }
}
