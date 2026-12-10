use super::{Element, Message, iced};
use iced::keyboard::{Event, Key, Modifiers, key::Named};
use iced::widget::{column, container, rich_text, row, scrollable, span, text};
use iced::{Center, Fill, Subscription, color, event};
use ruri_protocol::{Language, language, tr};
use std::time::Instant;
use uikit::layout::gap;
use uikit::widgets::Button;

#[derive(Debug, Clone)]
pub(super) enum Change {
    Type(char),
    Delete,
    Restart,
    Next,
}

pub(super) fn events() -> Subscription<Message> {
    event::listen_with(|event, _, _| {
        let iced::Event::Keyboard(Event::KeyPressed {
            text,
            key,
            physical_key,
            modifiers,
            ..
        }) = event
        else {
            return None;
        };
        let change = if modifiers == Modifiers::COMMAND && key.to_latin(physical_key) == Some('r') {
            Change::Restart
        } else if modifiers.command() || modifiers.alt() || modifiers.logo() {
            return None;
        } else if key == Key::Named(Named::Backspace) {
            Change::Delete
        } else if key == Key::Named(Named::Enter) {
            Change::Next
        } else {
            let text = text?;
            let mut chars = text.chars();
            let ch = chars.next()?;
            if ch.is_control() || chars.next().is_some() {
                return None;
            }
            Change::Type(ch)
        };
        Some(Message::Practice(change))
    })
}

pub(super) struct Practice {
    lines: Vec<String>,
    index: usize,
    typed: Vec<bool>,
    started: Option<Instant>,
    attempts: usize,
    errors: usize,
    wpm: u32,
}

impl Practice {
    pub fn new(lines: Vec<String>) -> Self {
        Self {
            lines,
            index: 0,
            typed: Vec::new(),
            started: None,
            attempts: 0,
            errors: 0,
            wpm: 0,
        }
    }

    pub fn update(&mut self, change: Change, now: Instant) {
        match change {
            Change::Next | Change::Restart => {
                if matches!(change, Change::Next) {
                    self.index = (self.index + 1) % self.lines.len();
                }
                self.typed.clear();
                self.started = None;
                self.attempts = 0;
                self.errors = 0;
                self.wpm = 0;
                return;
            }
            Change::Delete => {
                self.typed.pop();
            }
            Change::Type(c) => {
                let Some(expected) = self.lines[self.index].chars().nth(self.typed.len()) else {
                    return;
                };
                self.started.get_or_insert(now);
                self.attempts += 1;
                self.errors += usize::from(c != expected);
                self.typed.push(c == expected);
            }
        }
        if let Some(start) = self.started {
            let seconds = now.duration_since(start).as_secs_f32();
            let correct = self.typed.iter().filter(|v| **v).count().saturating_sub(1);
            self.wpm = (correct as f32 * 12.0 / seconds.max(1.0)).round() as u32;
        }
    }

    pub fn view(&self, dark: bool) -> Element<'_> {
        let line = &self.lines[self.index];
        let done = self.typed.len() == line.chars().count();
        let title = if done {
            tr("Complete", "Готово")
        } else {
            tr("Typing Practice", "Тренировка печати")
        };
        let progress = format!("{title}   {} / {}", self.index + 1, self.lines.len());
        let accuracy = 100 - 100 * self.errors / self.attempts.max(1);
        let stats = match language() {
            Language::En => format!("{} WPM   {accuracy}% accuracy", self.wpm),
            Language::Ru => format!("{} сл/мин   Точность {accuracy}%", self.wpm),
        };
        let header = row![
            Button::secondary(tr("Back", "Назад"))
                .hug()
                .on_press(Message::Back),
            text(progress).width(Fill).align_x(Center),
            Button::secondary(tr("Next", "Далее"))
                .hug()
                .on_press(Message::Practice(Change::Next))
        ]
        .align_y(Center);
        let footer = row![
            text(stats).width(Fill),
            Button::secondary(if cfg!(target_os = "macos") {
                tr("Restart   ⌘R", "Заново   ⌘R")
            } else {
                tr("Restart   Ctrl+R", "Заново   Ctrl+R")
            })
                .hug()
                .on_press(Message::Practice(Change::Restart))
        ]
        .align_y(Center);
        let muted = if dark {
            color!(0x9ca8bd)
        } else {
            color!(0x64748b)
        };
        let spans: Vec<_> = line
            .chars()
            .enumerate()
            .map(|(i, c)| {
                let s = span::<(), iced::Font>(c.to_string());
                match self.typed.get(i) {
                    Some(true) => s.color(if dark {
                        color!(0x55d79c)
                    } else {
                        color!(0x047857)
                    }),
                    Some(false) => s.color(color!(0xe34c59)).underline(true),
                    None if i == self.typed.len() => {
                        s.background(color!(0x3165ca)).color(iced::Color::WHITE)
                    }
                    None => s.color(muted),
                }
            })
            .collect();
        let body = rich_text(spans).size(25).line_height(1.65);
        let passage = container(scrollable(container(body).width(Fill))).center_y(Fill);
        column![header, passage, footer]
            .padding(gap::XL)
            .spacing(gap::LG)
            .into()
    }
}

#[cfg(test)]
#[path = "../tests/practice/mod.rs"]
mod tests;
