//! One question with several editable fields.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Paragraph;
use ratatui_textarea::TextArea;
use tokio::sync::oneshot;
use unicode_width::UnicodeWidthStr;

use crate::console::{FormField, FormPatch};
use crate::entry::{edit_area, render_area};

struct Field {
    original: FormField,
    area: TextArea<'static>,
}

pub(crate) struct Form {
    fields: Vec<Field>,
    focused: usize,
    reply: oneshot::Sender<Option<FormPatch>>,
}

pub(crate) enum FormStep {
    Stay,
    Submit,
    Cancel,
}

impl Form {
    pub(crate) fn new(fields: Vec<FormField>, reply: oneshot::Sender<Option<FormPatch>>) -> Self {
        let fields = fields
            .into_iter()
            .map(|original| Field {
                area: edit_area(original.value.split('\n').map(str::to_owned).collect()),
                original,
            })
            .collect();
        Self {
            fields,
            focused: 0,
            reply,
        }
    }

    pub(crate) fn abandoned(&self) -> bool {
        self.reply.is_closed()
    }

    pub(crate) fn rows(&self) -> u16 {
        let rows = self
            .fields
            .iter()
            .map(|field| field.area.lines().len())
            .sum::<usize>();
        u16::try_from(rows + 1).unwrap_or(u16::MAX)
    }

    pub(crate) fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.fields[self.focused].area.insert_str(text);
    }

    pub(crate) fn key(&mut self, key: KeyEvent) -> FormStep {
        if key.kind == KeyEventKind::Release {
            return FormStep::Stay;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return FormStep::Cancel,
            KeyCode::Char('c' | 'd') if control => return FormStep::Cancel,
            KeyCode::Enter => return FormStep::Submit,
            KeyCode::Up | KeyCode::BackTab => self.previous(),
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => self.previous(),
            KeyCode::Down | KeyCode::Tab => self.focused = (self.focused + 1) % self.fields.len(),
            _ => {
                self.fields[self.focused].area.input(key);
            }
        }
        FormStep::Stay
    }

    fn previous(&mut self) {
        self.focused = (self.focused + self.fields.len() - 1) % self.fields.len();
    }

    pub(crate) fn finish(self, submitted: bool) {
        let answer = submitted.then(|| {
            self.fields
                .into_iter()
                .filter_map(|field| {
                    let value = field.area.lines().join("\n");
                    (value != field.original.value).then_some((field.original.key, value))
                })
                .collect()
        });
        let _ = self.reply.send(answer);
    }

    pub(crate) fn render(&self, frame: &mut Frame, area: Rect) -> Position {
        let mut cursor = Position::new(area.x, area.y);
        if area.is_empty() {
            return cursor;
        }

        let footer = u16::from(usize::from(area.height) > self.fields.len());
        let available = usize::from(area.height - footer);
        let count = self.fields.len().min(available);
        let start = (self.focused + 1).saturating_sub(count);
        let mut extra = available - count;
        let label_width = self
            .fields
            .iter()
            .map(|field| field.original.label.width() + 2)
            .max()
            .and_then(|width| u16::try_from(width).ok())
            .unwrap_or(area.width);
        let label_width =
            label_width.min((area.width / 2).max(1).min(area.width.saturating_sub(1)));
        let mut y = area.y;
        for (index, field) in self.fields.iter().enumerate().skip(start).take(count) {
            let more = extra.min(field.area.lines().len().saturating_sub(1));
            let height = (more + 1) as u16;
            extra -= more;
            let style = if index == self.focused {
                Style::new().add_modifier(Modifier::BOLD)
            } else {
                Style::new()
            };
            frame.render_widget(
                Paragraph::new(format!("{}: ", field.original.label)).style(style),
                Rect::new(area.x, y, label_width, height),
            );
            let position = render_area(
                frame,
                &field.area,
                Rect::new(area.x + label_width, y, area.width - label_width, height),
            );
            if index == self.focused {
                cursor = position;
            }
            y += height;
        }
        if footer != 0 {
            frame.render_widget(
                Paragraph::new("Enter submit · Esc cancel")
                    .style(Style::new().fg(crate::bindings::card::DIM)),
                Rect::new(area.x, y, area.width, 1),
            );
        }
        cursor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> (Form, oneshot::Receiver<Option<FormPatch>>) {
        let (reply, answer) = oneshot::channel();
        let fields = [("name", "Name", "Pablo"), ("about", "Bio", "First\nSecond")]
            .into_iter()
            .map(|(key, label, value)| FormField {
                key: key.to_owned(),
                label: label.to_owned(),
                value: value.to_owned(),
            })
            .collect();
        (Form::new(fields, reply), answer)
    }

    #[test]
    fn arrows_and_tabs_move_between_prefilled_fields_and_enter_submits_changes() {
        let (mut form, mut reply) = form();
        assert_eq!(form.focused, 0);
        assert_eq!(form.fields[0].area.lines(), ["Pablo"]);
        assert_eq!(form.fields[1].area.lines(), ["First", "Second"]);
        for (code, modifiers, focused) in [
            (KeyCode::Down, KeyModifiers::NONE, 1),
            (KeyCode::Up, KeyModifiers::NONE, 0),
            (KeyCode::Tab, KeyModifiers::NONE, 1),
            (KeyCode::BackTab, KeyModifiers::SHIFT, 0),
            (KeyCode::Tab, KeyModifiers::SHIFT, 1),
        ] {
            assert!(matches!(
                form.key(KeyEvent::new(code, modifiers)),
                FormStep::Stay
            ));
            assert_eq!(form.focused, focused);
        }
        form.paste(" line");
        assert!(matches!(
            form.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            FormStep::Submit
        ));
        form.finish(true);
        assert_eq!(
            reply.try_recv().unwrap().unwrap(),
            FormPatch::from([("about".into(), "First\nSecond line".into())])
        );
    }

    #[test]
    fn escape_and_control_c_cancel_without_a_patch() {
        for (code, modifiers) in [
            (KeyCode::Esc, KeyModifiers::NONE),
            (KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let (mut form, mut reply) = form();
            form.paste(" edit");
            assert!(matches!(
                form.key(KeyEvent::new(code, modifiers)),
                FormStep::Cancel
            ));
            form.finish(false);
            assert_eq!(reply.try_recv().unwrap(), None);
        }
    }

    #[test]
    fn unchanged_fields_are_omitted_and_clearing_is_an_explicit_empty_value() {
        let (form, mut reply) = form();
        form.finish(true);
        assert!(reply.try_recv().unwrap().unwrap().is_empty());

        let (mut form, mut reply) = self::form();
        for _ in "Pablo".chars() {
            form.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        }
        form.finish(true);
        assert_eq!(
            reply.try_recv().unwrap().unwrap(),
            FormPatch::from([("name".into(), String::new())])
        );
    }
}
