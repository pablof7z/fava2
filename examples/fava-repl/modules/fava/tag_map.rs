//! The REPL's `TagMapWidget`: `TagMapWidget::new($tags)` starts a `LiveQuery` of hashtags sorted
//! by how many events name each, and draws the ranking as a live card: each hashtag with how many
//! follows list it, when the query reads one interests list per follow. The query is the
//! widget's own operation, so a feed that reads the same `$tags` in a filter field starts it
//! again under its own settings; the relay shares the REQs.

use std::any::Any;
use std::sync::Arc;

use fava::{By, Seen, ValueSubscription};
use fava_live::Changes;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};
use serde_json::json;

use crate::bindings::card::{
    AMBER, BAR, BG, BLUE, DIM, FG, GREEN, Selection, badge, blank, bold, count, pad, row, styled,
};
use crate::module::{Failure, Function, TypeBinding};
use crate::value::{AppObject, Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

use super::params;

/// How many hashtags the card lists; the rest are counted.
const SHOWN: usize = 15;

/// The widest bar, in columns.
const BAR_WIDTH: usize = 20;

type Ranking = ValueSubscription<String, Vec<(String, Seen)>>;

pub(super) fn binding() -> TypeBinding {
    TypeBinding::new(
        "TagMapWidget",
        vec![Function::sync(
            "new",
            None,
            params![("tags", "LiveQuery<String>")],
            "REPL only: fn new(tags: LiveQuery<String>) -> TagMapWidget",
            "Starts the query of hashtags sorted by how many events name each (`.sorted(By::Count).start()`) and draws the ranking as a live card: each hashtag with how many follows list it.",
            |call| {
                let query = match call.arg(0) {
                    Value::Native(Native::LiveQuery(query)) => query.get::<String>(),
                    _ => None,
                }
                .ok_or_else(|| {
                    Failure::repl(
                        "argument `tags: LiveQuery<String>`: expected a query of text, such as `$fava.subscribe(..).flat_map(hashtags)`",
                    )
                })?;
                Ok(Value::Native(Native::App(Arc::new(TagMap {
                    ranking: Arc::new(query.sorted(By::Count).start()),
                }))))
            },
        )],
    )
    .with_widget(TagMapCard)
}

/// A started ranking of hashtags, kept across lines.
pub(crate) struct TagMap {
    ranking: Arc<Ranking>,
}

impl TagMap {
    fn ranking(&self) -> Vec<(String, Seen)> {
        self.ranking.live().snapshot().as_ref().clone()
    }

    /// Whether the relays answered: `None` while no request is open, else whether every one has
    /// its EOSE.
    fn caught_up(&self) -> Option<bool> {
        let requests = self.ranking.requests().snapshot();
        (!requests.is_empty()).then(|| {
            requests
                .iter()
                .all(|request| request.progress.snapshot().eose)
        })
    }
}

impl AppObject for TagMap {
    fn type_name(&self) -> &'static str {
        "TagMapWidget"
    }

    fn is_clone(&self) -> bool {
        false
    }

    fn render(&self) -> serde_json::Value {
        json!(
            self.ranking()
                .iter()
                .map(|(tag, seen)| json!({ "tag": tag, "follows": seen.events }))
                .collect::<Vec<_>>()
        )
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.ranking.live().changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Draws a hashtag ranking.
pub(crate) struct TagMapCard;

impl TagMapCard {
    fn lines(map: &TagMap, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let ranking = map.ranking();
        let (word, colour) = match map.caught_up() {
            None => ("no relay requests", DIM),
            Some(true) => ("eose received", GREEN),
            Some(false) => ("waiting for eose", AMBER),
        };
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge(word, colour),
                Span::raw("  "),
                bold("Hashtags", FG),
                styled("  by how many follows list each", DIM),
            ],
            vec![styled(count(ranking.len(), "hashtag"), DIM), Span::raw(" ")],
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));
        if ranking.is_empty() {
            lines.push(row(vec![styled("  none yet", DIM)], Vec::new(), width, BG));
        }
        let most = ranking.first().map_or(1, |(_, seen)| seen.events.max(1));
        let column = ranking
            .iter()
            .take(SHOWN)
            .map(|(tag, _)| tag.chars().count())
            .max()
            .unwrap_or(0)
            + 3;
        for (tag, seen) in ranking.iter().take(SHOWN) {
            let filled = (seen.events * BAR_WIDTH).div_ceil(most);
            lines.push(row(
                vec![
                    styled("  #", DIM),
                    styled(pad(tag, column), FG),
                    styled(pad(&"█".repeat(filled), BAR_WIDTH + 2), BLUE),
                    styled(count(seen.events, "follow"), DIM),
                ],
                Vec::new(),
                width,
                BG,
            ));
        }
        if ranking.len() > SHOWN {
            lines.push(row(
                vec![styled(
                    format!("  … and {} more", ranking.len() - SHOWN),
                    DIM,
                )],
                Vec::new(),
                width,
                BG,
            ));
        }
        lines.push(blank(width));
        lines
    }
}

impl Widget for TagMapCard {
    type State = TagMap;

    fn state(value: &Value) -> Option<&TagMap> {
        match value {
            Value::Native(Native::App(object)) => object.as_any().downcast_ref::<TagMap>(),
            _ => None,
        }
    }

    /// `#` and how many hashtags the ranking holds.
    fn chip(&self, map: &TagMap, _: Pulse) -> Vec<Span<'static>> {
        vec![
            bold("#", BLUE),
            styled(format!("{}", map.ranking.live().snapshot().len()), FG),
        ]
    }

    fn height(&self, map: &TagMap, _: usize, width: u16) -> u16 {
        u16::try_from(Self::lines(map, None, usize::from(width)).len()).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        map: &TagMap,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Self::lines(map, focus, usize::from(area.width))).render(area, buffer);
    }

    fn rows(&self, _: &TagMap, variable: &str) -> Vec<Row> {
        vec![Row {
            actions: vec![Action::new('x', "hide", format!("/hide {variable}"))],
        }]
    }

    fn done(&self, _: &TagMap) -> bool {
        false
    }

    fn summary(&self, map: &TagMap) -> Vec<Span<'static>> {
        vec![Span::raw(count(
            map.ranking.live().snapshot().len(),
            "hashtag",
        ))]
    }

    /// The ranking, the relay requests and their progress.
    fn changes(&self, map: &TagMap) -> Vec<Changes> {
        let requests = map.ranking.requests();
        let mut changes = vec![map.ranking.live().changes(), requests.changes()];
        for request in requests.snapshot().iter() {
            changes.push(request.progress.changes());
        }
        changes
    }
}
