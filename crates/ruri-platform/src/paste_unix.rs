use ruri_protocol::tr;

#[cfg(target_os = "macos")]
#[path = "paste_macos.rs"]
mod backend;
#[cfg(target_os = "linux")]
#[path = "paste_x11.rs"]
mod backend;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target(u64);

impl Target {
    pub fn foreground() -> Option<Self> {
        crate::unix_target::foreground_window().map(Self)
    }

    pub fn handle(self) -> Option<u64> {
        Some(self.0)
    }

    pub fn clipboard_sequence() -> u32 {
        backend::sequence()
    }

    pub async fn wait_for_focus(self, sequence: u32) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        backend::return_focus(self.0);
        for _ in 0..30 {
            tokio::time::sleep(std::time::Duration::from_millis(16)).await;
            if sequence == 0 || sequence != Self::clipboard_sequence() {
                return Err(cancelled());
            }
            if let Some(active) = Self::foreground() {
                if active != self {
                    return Err(cancelled());
                }
                return Ok(());
            }
        }
        Err(cancelled())
    }

    pub fn paste(self, sequence: u32) -> Result<(), String> {
        if sequence == 0
            || Self::clipboard_sequence() != sequence
            || Self::foreground() != Some(self)
        {
            return Err(cancelled());
        }
        backend::send(self.0, sequence).ok_or_else(|| {
            tr(
                "Automatic paste unavailable. Paste manually from the clipboard.",
                "Автовставка недоступна. Вставьте текст вручную из буфера обмена.",
            )
            .into()
        })
    }
}

fn cancelled() -> String {
    tr(
        "Window or clipboard changed. Paste cancelled.",
        "Окно или буфер обмена изменились. Вставка отменена.",
    )
    .into()
}
