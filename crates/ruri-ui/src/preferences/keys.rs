use super::{Draft, Kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Theme,
    Enable(usize),
    Global(usize),
    Field(usize, usize),
    Delay,
    Keep,
}

impl Choice {
    pub(super) fn plugin(self) -> Option<usize> {
        match self {
            Self::Enable(i) | Self::Global(i) | Self::Field(i, _) => Some(i),
            Self::Theme | Self::Delay | Self::Keep => None,
        }
    }
}

impl Draft {
    fn choices(&self) -> impl Iterator<Item = Choice> + '_ {
        let selected = self.selected;
        let plugins = self.plugins.iter().enumerate().flat_map(move |(i, p)| {
            let fields = p
                .manifest
                .settings
                .iter()
                .enumerate()
                .filter_map(move |(j, f)| {
                    let choice = Choice::Field(i, j);
                    let adjustable =
                        matches!(f.kind, Kind::Toggle | Kind::Checkbox | Kind::Select(_));
                    (adjustable || selected == choice).then_some(choice)
                });
            std::iter::once(Choice::Enable(i))
                .chain((!ruri_core::session::command_palette(p)).then_some(Choice::Global(i)))
                .chain(fields)
        });
        [Choice::Theme, Choice::Keep, Choice::Delay]
            .into_iter()
            .chain(plugins)
    }

    pub(super) fn step(&mut self, delta: isize) {
        let current = self.choices().position(|c| c == self.selected).unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(self.choices().count() as isize);
        let choice = self.choices().nth(next as usize).unwrap_or(Choice::Theme);
        self.selected = choice;
    }

    pub(super) fn adjust(&mut self, delta: isize) {
        match self.selected {
            Choice::Theme => self.config.theme = crate::theme::step(self.config.theme, delta),
            Choice::Enable(i) => self.plugins[i].enabled = !self.plugins[i].enabled,
            Choice::Global(i) => self.plugins[i].global = !self.plugins[i].global,
            Choice::Keep => self.config.keep_window = !self.config.keep_window,
            Choice::Delay => {
                self.config.debounce_ms = self
                    .config
                    .debounce_ms
                    .saturating_add_signed(delta as i64)
                    .min(500);
            }
            Choice::Field(i, j) => {
                let p = &mut self.plugins[i];
                let f = &p.manifest.settings[j];
                let current = &p.settings[&f.id];
                if let Some(next) = crate::fields::adjust(&f.kind, current, delta) {
                    p.settings.insert(f.id.clone(), next);
                }
            }
        }
    }
}
