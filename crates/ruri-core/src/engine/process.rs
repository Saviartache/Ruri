use super::Fault;
use crate::Plugin;
use ruri_protocol::{Method, Outcome, Request, Response, VERSION, read_frame, write_frame};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::BufReader;
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::timeout;

pub(super) struct Process {
    child: Child,
    writer: mpsc::Sender<Request>,
    reader: mpsc::Receiver<Result<Response, Fault>>,
    pipes: JoinSet<()>,
}

fn launch(plugin: &Plugin) -> Result<Child, Fault> {
    let path = &plugin.executable;
    if !path.is_absolute()
        || !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || path.canonicalize().ok().as_ref() != Some(path)
    {
        return Err("Plugin executable is unavailable or has moved");
    }
    #[cfg(windows)]
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("Windows plugins require a native executable");
    }
    let mut command = Command::new(path);
    command
        .current_dir(path.parent().ok_or("Missing plugin directory")?)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env_clear();
    // Do not leak credentials from the environment of the launching terminal.
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "SystemRoot",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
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
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command.spawn().map_err(|_| "Cannot start plugin")
}

async fn read(stdout: ChildStdout, tx: mpsc::Sender<Result<Response, Fault>>) {
    let mut reader = BufReader::new(stdout);
    let mut buffer = Vec::new();
    loop {
        let frame = match read_frame::<_, Response>(&mut reader, &mut buffer).await {
            Ok(Some(value)) if value.validate().is_ok() => Ok(value),
            Ok(None) => Err("Plugin disconnected"),
            _ => Err("Invalid plugin response"),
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
        let mut stdin = child.stdin.take().ok_or("Missing plugin stdin")?;
        let stdout = child.stdout.take().ok_or("Missing plugin stdout")?;
        let (writer, mut requests) = mpsc::channel::<Request>(12);
        let (tx, reader) = mpsc::channel(4);
        let mut pipes = JoinSet::new();
        pipes.spawn(read(stdout, tx.clone()));
        pipes.spawn(async move {
            while let Some(request) = requests.recv().await {
                if write_frame(&mut stdin, &request).await.is_err() {
                    let _ = tx.send(Err("Cannot write to plugin")).await;
                    break;
                }
            }
        });
        Ok(Self {
            child,
            writer,
            reader,
            pipes,
        })
    }

    pub(super) fn send(&self, request: Request) -> Result<(), Fault> {
        self.writer
            .try_send(request)
            .map_err(|_| "Plugin is not reading requests")
    }

    pub(super) async fn receive(&mut self) -> Result<Response, Fault> {
        self.reader.recv().await.ok_or("Plugin I/O failed")?
    }

    pub(super) async fn initialize(&mut self, plugin: &Plugin) -> Result<(), Fault> {
        let method = Method::Initialize {
            protocol_version: VERSION,
            settings: plugin.settings.clone(),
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
            Ok(Ok(Response::Failure { id: 0, .. })) => {
                Err("Plugin initialization failed. Check settings and folder access")
            }
            Ok(Err(message)) => Err(message),
            Ok(_) => Err("Incompatible plugin handshake"),
            Err(_) => Err("Plugin initialization timed out"),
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
