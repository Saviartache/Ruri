use super::Fault;
use crate::Plugin;
use ruri_protocol::{Method, Outcome, Request, Response, VERSION, read_frame, tr, write_frame};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::timeout;

pub(super) struct Process {
    child: Child,
    #[cfg(windows)]
    foreground_shortcuts: bool,
    writer: mpsc::Sender<Request>,
    reader: mpsc::Receiver<Result<Response, Fault>>,
    pipes: JoinSet<()>,
}

fn executable_command(program: &Path) -> Result<Command, Fault> {
    let mut command = Command::new(program);
    // Keep an external plugin directory out of the host's startup DLL search path.
    command.current_dir(program.parent().ok_or(tr(
        "Missing executable directory",
        "Не найдена папка исполняемого файла",
    ))?);
    Ok(command)
}

#[cfg(any(windows, test))]
fn windows_command(path: &Path) -> Result<Command, Fault> {
    match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("exe") => executable_command(path),
        Some(ext) if ext.eq_ignore_ascii_case("dll") => {
            let host = std::env::current_exe()
                .and_then(|exe| exe.canonicalize())
                .map_err(|_| tr("Cannot locate plugin host", "Не найден хост плагинов"))?;
            let mut command = executable_command(&host)?;
            command.arg("--plugin-host").arg(path);
            Ok(command)
        }
        _ => Err(tr(
            "Windows plugins require a native executable or DLL",
            "Плагин Windows должен быть файлом EXE или DLL",
        )),
    }
}

fn launch(plugin: &Plugin) -> Result<Child, Fault> {
    let path = &plugin.executable;
    if !path.is_absolute()
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || path.canonicalize().ok().as_ref() != Some(path)
    {
        return Err(tr(
            "Plugin executable is unavailable or has moved",
            "Файл плагина недоступен или перемещён",
        ));
    }
    #[cfg(windows)]
    let mut command = windows_command(path)?;
    #[cfg(not(windows))]
    let mut command = executable_command(path)?;
    command
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env_clear()
        .env(
            ruri_protocol::LANGUAGE_ENV,
            ruri_protocol::language().code(),
        );
    // Do not leak credentials from the environment of the launching terminal.
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramData",
        "SystemRoot",
        "XDG_DATA_HOME",
        "XDG_DATA_DIRS",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_TYPE",
        "DBUS_SESSION_BUS_ADDRESS",
        "DISPLAY",
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
        "SWAYSOCK",
        "PULSE_SERVER",
        "LANG",
        "TMPDIR",
        "TEMP",
        "TMP",
        "PATH",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    // WAYLAND_SOCKET is a descriptor number, not an inheritable display name.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_SOCKET").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
    {
        command.env("XDG_SESSION_TYPE", "wayland");
    }
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
        .spawn()
        .map_err(|_| tr("Cannot start plugin", "Не удалось запустить плагин"))
}

async fn read(stdout: ChildStdout, tx: mpsc::Sender<Result<Response, Fault>>) {
    let mut reader = BufReader::new(stdout);
    let mut buffer = Vec::new();
    loop {
        let frame = match read_frame::<_, Response>(&mut reader, &mut buffer).await {
            Ok(Some(value)) if value.validate().is_ok() => Ok(value),
            Ok(None) => Err(tr("Plugin disconnected", "Плагин отключился")),
            _ => Err(tr("Invalid plugin response", "Некорректный ответ плагина")),
        };
        let terminate = frame.is_err();
        if tx.send(frame).await.is_err() || terminate {
            return;
        }
    }
}

impl Process {
    pub(super) fn spawn(plugin: &Plugin) -> Result<Self, Fault> {
        let mut child = launch(plugin)?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or(tr("Missing plugin stdin", "Нет канала ввода плагина"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or(tr("Missing plugin stdout", "Нет канала вывода плагина"))?;
        let (writer, mut requests) = mpsc::channel::<Request>(12);
        let (tx, reader) = mpsc::channel(4);
        let mut pipes = JoinSet::new();
        pipes.spawn(read(stdout, tx.clone()));
        pipes.spawn(async move {
            while let Some(request) = requests.recv().await {
                if write_frame(&mut stdin, &request).await.is_err() {
                    let _ = tx
                        .send(Err(tr(
                            "Cannot write to plugin",
                            "Не удалось отправить запрос плагину",
                        )))
                        .await;
                    break;
                }
            }
        });
        Ok(Self {
            child,
            #[cfg(windows)]
            foreground_shortcuts: plugin.bundled
                && plugin.manifest.host.shortcut_list.is_some()
                && plugin
                    .manifest
                    .permissions
                    .contains(&ruri_protocol::Permission::ShortcutList)
                && plugin
                    .manifest
                    .permissions
                    .contains(&ruri_protocol::Permission::ForegroundWindow),
            writer,
            reader,
            pipes,
        })
    }

    pub(super) fn send(&self, request: Request) -> Result<(), Fault> {
        let permit = self.writer.try_reserve().map_err(|_| {
            tr(
                "Plugin is not reading requests",
                "Плагин не принимает запросы",
            )
        })?;
        #[cfg(windows)]
        if self.foreground_shortcuts
            && (super::NATIVE_LAUNCH..super::CONTROL).contains(&request.id)
            && matches!(&request.method, Method::CommandExecute(call)
                if call.action_id.strip_prefix("shortcut.").is_some_and(|s| s.parse::<usize>().is_ok()))
            && let Some(pid) = self.child.id()
        {
            // SAFETY: this live Child owns pid. The host received WM_HOTKEY and delegates
            // foreground activation only to its selected worker, which reports any denial.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid) };
        }
        permit.send(request);
        Ok(())
    }

    pub(super) async fn receive(&mut self) -> Result<Response, Fault> {
        self.reader
            .recv()
            .await
            .ok_or(tr("Plugin I/O failed", "Ошибка связи с плагином"))?
    }

    pub(super) async fn initialize(&mut self, plugin: &Plugin) -> Result<(), Fault> {
        let method = Method::Initialize {
            protocol_version: VERSION,
            settings: plugin.initial_settings(),
        };
        self.send(Request::new(0, method))?;
        match timeout(Duration::from_secs(3), self.receive()).await {
            Ok(Ok(Response::Success {
                id: 0,
                result:
                    Outcome::Ready {
                        protocol_version: VERSION,
                    },
            })) => Ok(()),
            Ok(Ok(Response::Failure { id: 0, .. })) => Err(tr(
                "Plugin initialization failed. Check settings and folder access",
                "Не удалось запустить плагин. Проверьте настройки и доступ к папкам",
            )),
            Ok(Err(message)) => Err(message),
            Ok(_) => Err(tr(
                "Incompatible plugin handshake",
                "Несовместимый протокол плагина",
            )),
            Err(_) => Err(tr(
                "Plugin initialization timed out",
                "Плагин не запустился вовремя",
            )),
        }
    }

    pub(super) async fn stop(mut self) {
        let grace = async {
            let _ = self
                .writer
                .send(Request::new(u64::MAX, Method::Shutdown))
                .await;
            drop(self.writer);
            // Drain the bounded pipe so a final response cannot deadlock exit.
            loop {
                tokio::select! {
                    result = self.child.wait() => return result,
                    frame = self.reader.recv() => {
                        if frame.is_none() {
                            return self.child.wait().await;
                        }
                    }
                }
            }
        };
        if !matches!(timeout(Duration::from_secs(1), grace).await, Ok(Ok(_)))
            && self.child.kill().await.is_err()
            && !matches!(self.child.try_wait(), Ok(Some(_)))
        {
            eprintln!("Failed to reap plugin process");
        }
        self.pipes.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn dll_path_is_one_native_argument_to_the_current_host() {
        let host = std::env::current_exe().unwrap().canonicalize().unwrap();
        let library = std::env::temp_dir()
            .join("Мои плагины & data")
            .join("test.DLL");
        let command = windows_command(&library).unwrap();
        let command = command.as_std();
        assert_eq!(command.get_program(), host.as_os_str());
        assert_eq!(command.get_current_dir(), host.parent());
        assert!(
            command
                .get_args()
                .eq([OsStr::new("--plugin-host"), library.as_os_str()])
        );
    }

    #[test]
    fn standalone_plugins_keep_their_own_directory_and_reject_script_hosts() {
        let plugin = std::env::temp_dir().join("example.exe");
        let command = windows_command(&plugin).unwrap();
        let command = command.as_std();
        assert_eq!(command.get_program(), plugin.as_os_str());
        assert_eq!(command.get_current_dir(), plugin.parent());
        assert_eq!(command.get_args().len(), 0);
        for extension in ["", "bat", "cmd", "dll.ps1"] {
            assert!(windows_command(&plugin.with_extension(extension)).is_err());
        }
    }
}
