use super::*;
use ruri_platform::Target;

#[derive(Debug, Clone)]
pub(crate) struct Paste {
    target: Target,
    generation: u64,
    step: Step,
}

#[derive(Debug, Clone)]
enum Step {
    Verify(String),
    Hide(u32),
    Send(Result<u32, String>),
}

impl Paste {
    pub(super) fn start(target: Target, generation: u64, text: String) -> Task<Message> {
        // The UI thread processes the clipboard write before sampling the revision.
        uikit::clipboard::write(text.clone()).chain(Task::done(Message::Paste(Self {
            target,
            generation,
            step: Step::Verify(text),
        })))
    }

    pub(crate) fn update(self, app: &mut App) -> Task<Message> {
        let Self {
            target,
            generation,
            step,
        } = self;
        if app.next_id != generation || app.target != Some(target) {
            return Task::none();
        }
        match step {
            Step::Verify(text) => {
                let revision = Target::clipboard_sequence();
                uikit::clipboard::read().map(move |actual| {
                    let valid = actual.as_ref() == Some(&text);
                    Message::Paste(Self {
                        target,
                        generation,
                        step: Step::Hide(if valid { revision } else { 0 }),
                    })
                })
            }
            Step::Hide(revision) => {
                if revision == 0 || revision != Target::clipboard_sequence() {
                    app.notice.show(
                        NeonStatus::Error,
                        tr(
                            "Clipboard changed. Paste cancelled.",
                            "Буфер обмена изменился. Вставка отменена.",
                        ),
                    );
                    return Task::none();
                }
                let hide = app.control(Control::Hide);
                let generation = app.next_id;
                hide.chain(Task::perform(
                    target.wait_for_focus(revision),
                    move |result| {
                        Message::Paste(Self {
                            target,
                            generation,
                            step: Step::Send(result.map(|()| revision)),
                        })
                    },
                ))
            }
            Step::Send(result) => {
                if !app.window.visible
                    && let Err(error) = result.and_then(|revision| target.paste(revision))
                {
                    app.notice.show(NeonStatus::Error, error);
                    return app.show_response();
                }
                Task::none()
            }
        }
    }
}
