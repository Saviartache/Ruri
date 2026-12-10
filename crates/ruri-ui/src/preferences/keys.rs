use super::{Draft, Kind};

enum Choice {
    Theme,
    Enable(usize),
    Global(usize),
    Field(usize, usize),
    Delay,
    Keep,
}

fn state(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

impl Draft {
    fn choices(&self) -> impl Iterator<Item = Choice> + '_ {
        let plugins = self.plugins.iter().enumerate().flat_map(|(i, p)| {
            let fields = p
                .manifest
                .settings
                .iter()
                .enumerate()
                .filter_map(move |(j, f)| {
                    matches!(f.kind, Kind::Toggle | Kind::Checkbox | Kind::Select(_))
                        .then_some(Choice::Field(i, j))
                });
            [Choice::Enable(i), Choice::Global(i)]
                .into_iter()
                .chain(fields)
        });
        std::iter::once(Choice::Theme)
            .chain(plugins)
            .chain([Choice::Delay, Choice::Keep])
    }

    pub(super) fn step(&mut self, delta: isize) {
        let count = self.choices().count();
        self.selected = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
    }

    pub(crate) fn hint(&self) -> String {
        let label = match self.choices().nth(self.selected).unwrap_or(Choice::Theme) {
            Choice::Theme => format!("Dark theme {}", state(self.config.dark)),
            Choice::Enable(i) => {
                let p = &self.plugins[i];
                format!("{} · enabled {}", p.manifest.name, state(p.enabled))
            }
            Choice::Global(i) => {
                let p = &self.plugins[i];
                format!("{} · global {}", p.manifest.name, state(p.global))
            }
            Choice::Field(i, j) => {
                let p = &self.plugins[i];
                let f = &p.manifest.settings[j];
                format!("{} · {}", f.title, p.settings[&f.id])
            }
            Choice::Delay => format!("Delay {} ms", self.config.debounce_ms),
            Choice::Keep => format!("Keep window {}", state(self.config.keep_window)),
        };
        let key = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        };
        format!("{key} ↑↓ select   {key} ←→ change     {label}")
    }

    pub(super) fn adjust(&mut self, delta: isize) {
        let choice = self.choices().nth(self.selected);
        match choice {
            Some(Choice::Theme) => self.config.dark = !self.config.dark,
            Some(Choice::Enable(i)) => self.plugins[i].enabled = !self.plugins[i].enabled,
            Some(Choice::Global(i)) => self.plugins[i].global = !self.plugins[i].global,
            Some(Choice::Keep) => self.config.keep_window = !self.config.keep_window,
            Some(Choice::Delay) => {
                self.config.debounce_ms = self
                    .config
                    .debounce_ms
                    .saturating_add_signed(delta as i64)
                    .min(500);
            }
            Some(Choice::Field(i, j)) => {
                let p = &mut self.plugins[i];
                let f = &p.manifest.settings[j];
                let current = &p.settings[&f.id];
                if let Some(next) = crate::fields::adjust(&f.kind, current, delta) {
                    p.settings.insert(f.id.clone(), next);
                }
            }
            None => {}
        }
    }
}
