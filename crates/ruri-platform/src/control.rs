/// The complete CLI vocabulary. Version is always handled in the invoking process.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Control {
    Show = 1,
    Hide = 2,
    Toggle = 3,
    Settings = 4,
    Quit = 5,
    Background = 6,
    Version = 7,
}

const COMMANDS: &[(&str, Control)] = &[
    ("--show", Control::Show),
    ("--hide", Control::Hide),
    ("--toggle", Control::Toggle),
    ("--settings", Control::Settings),
    ("--quit", Control::Quit),
    ("--background", Control::Background),
    ("--version", Control::Version),
];

impl Control {
    /// Parses zero or one argument, excluding the executable name.
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let Some(arg) = args.next() else {
            return Ok(Self::Show);
        };
        COMMANDS
            .iter()
            .find(|(flag, _)| *flag == arg)
            .filter(|_| args.next().is_none())
            .map(|&(_, command)| command)
            .ok_or_else(|| {
                let usage = ruri_protocol::tr("Usage", "Использование");
                format!("{usage}: ruri [--show|--hide|--toggle|--settings|--background|--quit|--version]")
            })
    }

    pub(crate) fn decode(code: u8) -> Option<Self> {
        COMMANDS
            .iter()
            .map(|&(_, command)| command)
            .find(|&command| command as u8 == code && command != Self::Version)
    }
}

/// Report the version without allocating a console window for normal GUI launches.
pub fn print_version(version: &str) -> std::io::Result<()> {
    use std::io::Write;
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        // SAFETY: Both calls use predefined constants and no borrowed buffers.
        // Preserve inherited stdout pipes when the caller captures the version.
        unsafe {
            if GetStdHandle(STD_OUTPUT_HANDLE).is_null()
                && AttachConsole(ATTACH_PARENT_PROCESS) == 0
            {
                return Err(std::io::Error::last_os_error());
            }
        }
    }
    writeln!(std::io::stdout().lock(), "Ruri {version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_vocabulary() {
        assert_eq!(Control::parse(std::iter::empty()), Ok(Control::Show));
        for &(flag, command) in COMMANDS {
            assert_eq!(Control::parse(std::iter::once(flag.into())), Ok(command));
        }
        assert!(Control::parse(["--quit".into(), "extra".into()].into_iter()).is_err());
        assert!(Control::parse(std::iter::once("--exec".into())).is_err());
        assert_eq!((0..=255).filter_map(Control::decode).count(), 6);
    }
}
