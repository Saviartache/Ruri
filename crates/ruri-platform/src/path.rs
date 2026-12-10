use ruri_protocol::tr;
use std::path::Path;

fn invalid_path() -> String {
    tr(
        "Expected an absolute local path",
        "Укажите абсолютный путь на локальном диске",
    )
    .into()
}

fn inaccessible(_: std::io::Error) -> &'static str {
    tr(
        "The item is missing or inaccessible",
        "Файл или папка недоступны либо не существуют",
    )
}

/// Opens an existing local file or directory, or its parent when revealing.
/// Run on a blocking worker, following a user action and a host permission check.
pub fn open_path(path: &Path, reveal: bool) -> Result<(), String> {
    if !local(path) {
        return Err(invalid_path());
    }
    let target = if reveal {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let target = target.canonicalize().map_err(inaccessible)?;
    if !local(&target) {
        return Err(invalid_path());
    }
    let metadata = target.metadata().map_err(inaccessible)?;
    if !(metadata.is_file() || metadata.is_dir()) {
        return Err(tr("Unsupported file type", "Неподдерживаемый тип файла").into());
    }
    #[cfg(target_os = "linux")]
    if let Some(mut command) = desktop_launcher(&target, reveal, metadata.is_file()) {
        return match command.status() {
            Ok(status) if status.success() => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(tr(
                "Install gio to launch desktop applications",
                "Для запуска приложений установите gio",
            )
            .into()),
            _ => Err(tr(
                "Could not launch this application",
                "Не удалось запустить приложение",
            )
            .into()),
        };
    }
    open::that(target).map_err(|_| {
        tr(
            "The system could not open this item",
            "Не удалось открыть файл или папку",
        )
        .into()
    })
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn desktop_launcher(target: &Path, reveal: bool, is_file: bool) -> Option<std::process::Command> {
    use std::process::{Command, Stdio};

    if reveal
        || !is_file
        || !target.extension()?.eq_ignore_ascii_case("desktop")
        || !matches!(
            target.parent()?.to_str()?,
            "/usr/share/applications" | "/usr/local/share/applications"
        )
    {
        return None;
    }
    let mut command = Command::new("/usr/bin/gio");
    command
        .arg("launch")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Some(command)
}

#[cfg(unix)]
fn local(path: &Path) -> bool {
    path.is_absolute()
}

#[cfg(windows)]
fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};

    path.is_absolute()
        && matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn launches_only_system_desktop_entries_as_a_single_path_argument() {
        for dir in ["/usr/share/applications", "/usr/local/share/applications"] {
            let path = Path::new(dir).join("A & B.desktop");
            let command = desktop_launcher(&path, false, true).unwrap();
            assert_eq!(command.get_program(), "/usr/bin/gio");
            assert!(command.get_args().eq(["launch".as_ref(), path.as_os_str()]));
            assert!(desktop_launcher(&path, true, true).is_none());
            assert!(desktop_launcher(&path, false, false).is_none());
        }
        for path in [
            "/tmp/unsafe.desktop",
            "/usr/share/applications/subdir/unsafe.desktop",
            "/usr/share/applications/../unsafe.desktop",
            "/usr/share/applications/example.desktop.txt",
        ] {
            assert!(desktop_launcher(Path::new(path), false, true).is_none());
        }
    }

    #[test]
    fn rejects_urls_and_shell_fragments_before_dispatch() {
        for input in ["", "--help", "../a", "file:///tmp", "https://example.org"] {
            assert!(open_path(Path::new(input), false).is_err());
        }
    }
}
