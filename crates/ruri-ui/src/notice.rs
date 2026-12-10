use super::{Message, NeonStatus};
use std::time::Duration;
use uikit::iced::{Subscription, futures::stream};

pub(super) struct Notice {
    pub text: String,
    pub status: NeonStatus,
}

#[derive(Default)]
pub(super) struct Notices {
    pub current: Option<Notice>,
    generation: u64,
}

impl Notices {
    pub fn show(&mut self, status: NeonStatus, text: impl Into<String>) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.current = Some(Notice { text, status });
    }

    pub fn startup_warnings(&mut self, warnings: Vec<String>) {
        if warnings.is_empty() {
            return;
        }
        let text = warnings.join(" · ");
        if let Some(notice) = &mut self.current {
            notice.text.push_str(" · ");
            notice.text.push_str(&text);
        } else {
            self.show(NeonStatus::Warning, text);
        }
    }

    pub fn clear(&mut self) {
        self.current = None;
    }

    pub fn expire(&mut self, generation: u64) {
        if self.generation == generation {
            self.clear();
        }
    }

    pub fn expiry(&self) -> Subscription<Message> {
        if self.current.is_none() {
            return Subscription::none();
        }
        // A replacement cancels the subscription, even if the text is identical.
        Subscription::run_with(self.generation, |&generation| {
            stream::once(async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Message::NoticeExpired(generation)
            })
        })
    }
}
