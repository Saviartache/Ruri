use super::Target;
use core_foundation::runloop::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopDefaultMode};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
use ruri_plugin_sdk::{HostOperation, NativePath, Outcome, RpcError, tr};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

// NSRunningApplication updates its focus state on turns of the main run loop.
pub fn run() -> std::io::Result<()> {
    let main = CFRunLoop::get_main();
    let worker = std::thread::Builder::new()
        .name("application-rpc".into())
        .spawn(move || {
            let result = ruri_plugin_sdk::run(crate::Launcher::default());
            main.stop();
            result
        })?;
    while !worker.is_finished() {
        let status = autoreleasepool(|_| {
            // SAFETY: this is the system-defined main run loop mode.
            CFRunLoop::run_in_mode(
                unsafe { kCFRunLoopDefaultMode },
                Duration::from_secs(1),
                false,
            )
        });
        if status == CFRunLoopRunResult::Finished {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    worker
        .join()
        .map_err(|_| std::io::Error::other("Application worker failed"))?
}

fn identify(app: &NSRunningApplication) -> Option<Target> {
    let pid = u32::try_from(app.processIdentifier()).ok()?;
    if pid == 0 || app.isTerminated() {
        return None;
    }
    Some(Target {
        path: app.bundleURL()?.path()?.to_string().into(),
        pid,
        started: app.launchDate()?.timeIntervalSince1970().to_bits(),
    })
}

pub(super) struct Desktop;

impl Desktop {
    pub fn connect() -> Result<Self, RpcError> {
        Ok(Self)
    }

    pub fn active(&self) -> Option<Target> {
        autoreleasepool(|_| {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            identify(&app)
        })
    }

    pub fn close(&self, target: &Target) {
        autoreleasepool(|_| {
            if let Some(app) =
                NSRunningApplication::runningApplicationWithProcessIdentifier(target.pid as i32)
                && app.activationPolicy() == NSApplicationActivationPolicy::Regular
                && identify(&app).as_ref() == Some(target)
                && self
                    .active()
                    .is_some_and(|active| active.path != target.path)
                && !app.isActive()
            {
                app.terminate();
            }
        });
    }
}

pub(crate) fn shortcut(path: &Path, action: &str) -> Result<Outcome, RpcError> {
    if action == "Toggle visibility"
        && autoreleasepool(|_| {
            NSWorkspace::sharedWorkspace()
                .frontmostApplication()
                .is_some_and(|app| identify(&app).is_some_and(|t| t.path == path) && app.hide())
        })
    {
        return Ok(Outcome::None);
    }
    let mut command = Command::new("/usr/bin/open");
    if action == "Launch" {
        command.arg("-n");
    }
    if command
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Ok(Outcome::None);
    }
    Err(RpcError::new(tr(
        "Cannot open the application",
        "Не удалось открыть приложение",
    )))
}

pub(crate) fn uninstall() -> Result<Outcome, RpcError> {
    Ok(Outcome::HostOperation(HostOperation::OpenPath(
        NativePath::from_path(Path::new("/Applications")),
    )))
}
