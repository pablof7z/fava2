//! The widget of an `AuthPrompt`: a status bar chip showing pending count, and an expanded card
//! listing pending NIP-42 challenges (with single-key approve/decline/pass actions) and recent
//! decisions.

use fava_live::Changes;
use fava_primitives::PublicKey;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget as _};

use super::AuthPromptObject;
use super::prompt::{DecisionRecord, PendingSnapshot};
use crate::bindings::card::{
    AMBER, BAR, BG, DIM, FG, GREEN, RED, Selection, badge, blank, bold, count, host, pad, row,
    styled,
};
use crate::value::{Native, Value};
use crate::widget::{Action, Pulse, Row, Widget};

/// Maximum recent decisions rendered in the card's history section.
const MAX_RECENT: usize = 5;

pub(super) struct AuthPromptCard;

fn account_label(account: Option<PublicKey>) -> String {
    match account {
        Some(pubkey) => pubkey.to_hex()[..8].to_owned(),
        None => "anonymous".to_owned(),
    }
}

fn hide(variable: &str) -> Action {
    Action::new('x', "hide", format!("/hide {variable}"))
}

impl AuthPromptCard {
    fn lines(prompt: &AuthPromptObject, focus: Option<usize>, width: usize) -> Vec<Line<'static>> {
        let (pending, history) = prompt.0.snapshot();
        Self::lines_from(&pending, &history, focus, width)
    }

    fn lines_from(
        pending: &[PendingSnapshot],
        history: &[DecisionRecord],
        focus: Option<usize>,
        width: usize,
    ) -> Vec<Line<'static>> {
        let selection = Selection(focus);
        let (badge_word, badge_colour) = if pending.is_empty() {
            ("idle".to_owned(), DIM)
        } else {
            (format!("{} pending", pending.len()), AMBER)
        };
        let mut lines = vec![row(
            vec![
                selection.margin(0, " "),
                badge(&badge_word, badge_colour),
                Span::raw("  "),
                bold("AuthPrompt", FG),
                styled(
                    format!(
                        "  {} · {}",
                        count(pending.len(), "pending"),
                        count(history.len(), "decided")
                    ),
                    DIM,
                ),
            ],
            Vec::new(),
            width,
            selection.background(0, BAR),
        )];
        lines.push(blank(width));
        if pending.is_empty() {
            lines.push(row(
                vec![styled("  no pending auth challenges", DIM)],
                Vec::new(),
                width,
                BG,
            ));
        } else {
            let host_column = pending
                .iter()
                .map(|entry| host(&entry.relay).chars().count())
                .max()
                .unwrap_or(0)
                + 3;
            for (index, entry) in pending.iter().enumerate() {
                let row_index = index + 1;
                let signer_span = if entry.has_signer {
                    styled("signer ready", GREEN)
                } else {
                    styled("needs signer", AMBER)
                };
                lines.push(row(
                    vec![
                        selection.margin(row_index, "  "),
                        bold(format!("#{}", entry.id), AMBER),
                        Span::raw("  "),
                        styled(pad(&host(&entry.relay), host_column), FG),
                        styled(pad(&account_label(entry.account), 11), DIM),
                        signer_span,
                    ],
                    Vec::new(),
                    width,
                    selection.background(row_index, BG),
                ));
            }
        }
        if !history.is_empty() {
            lines.push(blank(width));
            lines.push(row(
                vec![
                    bold("  Recent", FG),
                    styled(format!("  {}", count(history.len(), "decision")), DIM),
                ],
                Vec::new(),
                width,
                BG,
            ));
            let recent: Vec<&DecisionRecord> = history.iter().rev().take(MAX_RECENT).collect();
            let host_column = recent
                .iter()
                .map(|record| host(&record.relay).chars().count())
                .max()
                .unwrap_or(0)
                + 3;
            for record in recent {
                let (mark, colour) = match record.decision {
                    "approved" => ("✓", GREEN),
                    "declined" => ("✕", RED),
                    _ => ("→", DIM),
                };
                lines.push(row(
                    vec![
                        Span::raw("  "),
                        styled(mark, colour),
                        Span::raw(" "),
                        styled(format!("#{}", record.id), DIM),
                        Span::raw("  "),
                        styled(pad(&host(&record.relay), host_column), FG),
                        styled(pad(&account_label(record.account), 11), DIM),
                        styled(record.decision, colour),
                    ],
                    Vec::new(),
                    width,
                    BG,
                ));
            }
            if history.len() > MAX_RECENT {
                lines.push(row(
                    vec![styled(
                        format!("  … and {} more", history.len() - MAX_RECENT),
                        DIM,
                    )],
                    Vec::new(),
                    width,
                    BG,
                ));
            }
        }
        lines.push(blank(width));
        lines
    }
}

impl Widget for AuthPromptCard {
    type State = AuthPromptObject;

    fn state(value: &Value) -> Option<&AuthPromptObject> {
        match value {
            Value::Native(Native::App(object)) => {
                object.as_any().downcast_ref::<AuthPromptObject>()
            }
            _ => None,
        }
    }

    /// Highlighted `● auth N pending` when pending > 0, quiet `○ auth 0` otherwise.
    fn chip(&self, prompt: &AuthPromptObject, _: Pulse) -> Vec<Span<'static>> {
        let pending = prompt.0.pending_count();
        if pending > 0 {
            vec![
                bold("●", AMBER),
                bold(format!(" auth {pending} pending"), AMBER),
            ]
        } else {
            vec![styled("○", DIM), styled(" auth 0", DIM)]
        }
    }

    fn height(&self, prompt: &AuthPromptObject, _: usize, width: u16) -> u16 {
        let lines = Self::lines(prompt, None, usize::from(width)).len();
        u16::try_from(lines).unwrap_or(u16::MAX)
    }

    fn draw(
        &self,
        prompt: &AuthPromptObject,
        _: Pulse,
        _: usize,
        focus: Option<usize>,
        area: Rect,
        buffer: &mut Buffer,
    ) {
        Paragraph::new(Self::lines(prompt, focus, usize::from(area.width))).render(area, buffer);
    }

    /// Row 0 is the title bar (`x hide`), followed by one row per pending challenge offering
    /// `a approve` (when a signer is attached), `d decline`, `p pass`, and `x hide`.
    fn rows(&self, prompt: &AuthPromptObject, variable: &str) -> Vec<Row> {
        let pending = prompt.0.pending();
        let mut rows = vec![Row {
            actions: vec![hide(variable)],
        }];
        for entry in pending {
            let mut actions = Vec::new();
            if entry.has_signer {
                actions.push(Action::new(
                    'a',
                    "approve",
                    format!("{variable}.approve({})", entry.id),
                ));
            }
            actions.push(Action::new(
                'd',
                "decline",
                format!("{variable}.decline({})", entry.id),
            ));
            actions.push(Action::new(
                'p',
                "pass",
                format!("{variable}.pass({})", entry.id),
            ));
            actions.push(hide(variable));
            rows.push(Row { actions });
        }
        rows
    }

    fn done(&self, _: &AuthPromptObject) -> bool {
        false
    }

    fn summary(&self, prompt: &AuthPromptObject) -> Vec<Span<'static>> {
        vec![Span::raw(format!(
            "{} pending, {} decided",
            prompt.0.pending_count(),
            prompt.0.history_count()
        ))]
    }

    fn changes(&self, prompt: &AuthPromptObject) -> Vec<Changes> {
        vec![prompt.0.revision_live().changes()]
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use fava::Session;
    use fava_live::Value as LiveValue;
    use fava_relay::AuthenticationChallenge;
    use fava_test_support::TestAccount;

    use super::*;
    use crate::bindings::auth_prompt::prompt::AuthPrompt;

    #[tokio::test]
    async fn chip_highlights_when_pending_and_is_quiet_when_empty() {
        let prompt = AuthPrompt::new();
        let object = AuthPromptObject(prompt.clone());
        let pulse = Pulse::new(Duration::ZERO);

        let quiet = AuthPromptCard.chip(&object, pulse);
        assert_eq!(quiet, vec![styled("○", DIM), styled(" auth 0", DIM)]);

        let _pending = prompt.decide_with_session(
            AuthenticationChallenge {
                relay: "wss://relay.example".parse().unwrap(),
                challenge: "ch".into(),
                account: None,
            },
            None,
        );
        let active = AuthPromptCard.chip(&object, pulse);
        assert_eq!(
            active,
            vec![bold("●", AMBER), bold(" auth 1 pending", AMBER)]
        );
    }

    #[tokio::test]
    async fn rows_and_card_lines_reflect_signer_availability_variable_name_and_history() {
        let prompt = AuthPrompt::new();
        let object = AuthPromptObject(prompt.clone());
        let alice = TestAccount::new("auth-card-alice");
        let session = LiveValue::new(Some(Session::from(alice.signer())));
        let policy = prompt.bound_policy(session.live());

        let _first = policy.decide(AuthenticationChallenge {
            relay: "wss://signed.example".parse().unwrap(),
            challenge: "c1".into(),
            account: Some(alice.public_key()),
        });
        let _second = policy.decide(AuthenticationChallenge {
            relay: "wss://anon.example".parse().unwrap(),
            challenge: "c2".into(),
            account: None,
        });

        let rows = AuthPromptCard.rows(&object, "$my_auth");
        assert_eq!(rows.len(), 3, "title row + 2 pending rows");
        assert_eq!(
            rows[0].actions,
            vec![Action::new('x', "hide", "/hide $my_auth")]
        );
        assert_eq!(
            rows[1].actions,
            vec![
                Action::new('a', "approve", "$my_auth.approve(1)"),
                Action::new('d', "decline", "$my_auth.decline(1)"),
                Action::new('p', "pass", "$my_auth.pass(1)"),
                Action::new('x', "hide", "/hide $my_auth"),
            ]
        );
        // Second challenge has no signer: no `a` approve action.
        assert_eq!(
            rows[2].actions,
            vec![
                Action::new('d', "decline", "$my_auth.decline(2)"),
                Action::new('p', "pass", "$my_auth.pass(2)"),
                Action::new('x', "hide", "/hide $my_auth"),
            ]
        );

        let text: String = AuthPromptCard::lines(&object, Some(1), 90)
            .into_iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let short_alice = &alice.public_key().to_hex()[..8];
        assert!(text.contains("2 PENDING"), "{text}");
        assert!(text.contains("#1"), "{text}");
        assert!(text.contains("signed.example"), "{text}");
        assert!(text.contains(short_alice), "{text}");
        assert!(text.contains("signer ready"), "{text}");
        assert!(text.contains("#2"), "{text}");
        assert!(text.contains("anon.example"), "{text}");
        assert!(text.contains("anonymous"), "{text}");
        assert!(text.contains("needs signer"), "{text}");

        // Decide the first challenge and verify the Recent history section renders.
        prompt.approve(1).unwrap();
        let after: String = AuthPromptCard::lines(&object, None, 90)
            .into_iter()
            .map(|line| line.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(after.contains("1 PENDING"), "{after}");
        assert!(after.contains("Recent"), "{after}");
        assert!(after.contains("approved"), "{after}");
        assert!(after.contains("signed.example"), "{after}");
    }
}
