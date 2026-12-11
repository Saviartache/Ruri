use crate::history::{History, Options};
use ruri_plugin_sdk::{
    HostOperation, Method, Outcome, RpcError, Search, SearchResult, Value, View, tr,
};
use ruri_storage::PrivateFile;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) struct Recording {
    options: Arc<Options>,
    history: History,
    dirty: bool,
    replay: Option<(Instant, u64)>,
}

fn fingerprint(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    text.hash(&mut hash);
    hash.finish()
}

fn now() -> Result<u64, RpcError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|t| t.as_secs())
        .map_err(|_| RpcError::new(tr("Check the system clock", "Проверьте системное время")))
}

fn storage_error() -> RpcError {
    RpcError::new(tr(
        "Cannot access private clipboard history",
        "Нет доступа к личной истории буфера обмена",
    ))
}

impl Recording {
    pub fn load(options: Arc<Options>) -> Result<Self, RpcError> {
        let history = if options.record {
            PrivateFile::Clipboard
                .load()
                .map_err(|_| storage_error())?
                .map(|bytes| serde_json::from_slice(&bytes).map_err(|_| storage_error()))
                .transpose()?
                .unwrap_or_default()
        } else {
            History::default()
        };
        let mut data = Self {
            options,
            history,
            dirty: false,
            replay: None,
        };
        data.expire()?;
        Ok(data)
    }

    fn save(&mut self) -> Result<(), RpcError> {
        self.dirty = true;
        let bytes = serde_json::to_vec(&self.history).map_err(|_| storage_error())?;
        PrivateFile::Clipboard
            .save(&bytes)
            .map_err(|_| storage_error())?;
        self.dirty = false;
        Ok(())
    }

    pub fn expire(&mut self) -> Result<(), RpcError> {
        if self.history.expire(now()?, self.options.ttl) || self.dirty {
            self.save()?;
        }
        Ok(())
    }

    fn is_replay(&mut self, text: &str) -> bool {
        self.replay.take().is_some_and(|(at, hash)| {
            at.elapsed() < Duration::from_secs(3) && hash == fingerprint(text)
        })
    }

    pub fn capture(&mut self, text: String) -> Result<(), RpcError> {
        if self.is_replay(&text) {
            return Ok(());
        }
        let time = now()?;
        if self.history.record(text, time) {
            self.history.expire(time, self.options.ttl);
            self.save()?;
        }
        Ok(())
    }

    fn enabled(&self) -> Result<(), RpcError> {
        if !self.options.record {
            return Err(RpcError::new(tr(
                "Enable recording in Settings → Plugins → Clipboard History",
                "Включите запись в разделе «Настройки → Плагины → История буфера обмена»",
            )));
        }
        Ok(())
    }

    pub fn search(&self, search: Search) -> Result<Vec<SearchResult>, RpcError> {
        self.enabled()?;
        Ok(self
            .history
            .search(&search.query, search.limit, self.options.copy))
    }

    pub fn invoke(&mut self, method: Method) -> Result<Outcome, RpcError> {
        let result = self.action(method)?;
        if let Outcome::HostOperation(HostOperation::Copy(text) | HostOperation::Paste(text)) =
            &result
        {
            self.replay = Some((Instant::now(), fingerprint(text)));
        }
        Ok(result)
    }

    fn action(&mut self, method: Method) -> Result<Outcome, RpcError> {
        let (Method::CommandExecute(call) | Method::ActionExecute(call)) = method else {
            return Err(RpcError::new(tr(
                "Unsupported clipboard operation",
                "Эта операция с буфером обмена не поддерживается",
            )));
        };
        let id = call.result_id.as_deref().unwrap_or_default();
        if call.action_id == "clear" {
            return Ok(Outcome::RequestConfirmation {
                message: tr(
                    "Delete all clipboard history saved by Ruri?",
                    "Удалить всю историю буфера обмена, сохранённую в Ruri?",
                )
                .into(),
                action_id: "erase".into(),
            });
        }
        if call.action_id == "erase" {
            self.history.clear();
            self.save()?;
            return Ok(Outcome::RefreshSearch(
                tr("Clipboard history cleared", "История буфера обмена очищена").into(),
            ));
        }
        self.enabled()?;
        match call.action_id.as_str() {
            "next" => self.history.next(),
            "reset" => {
                self.history.reset();
                Ok(Outcome::Notification(
                    tr(
                        "Paste sequence reset",
                        "Вставка начнётся с первого элемента",
                    )
                    .into(),
                ))
            }
            "delete" => {
                self.history.delete(id)?;
                self.save()?;
                Ok(Outcome::RefreshSearch(
                    tr("Clipboard item deleted", "Элемент удалён из истории").into(),
                ))
            }
            "preview" => Ok(Outcome::PushView(View::Detail {
                id: "preview".into(),
                title: tr("Clipboard item", "Элемент буфера обмена").into(),
                fields: vec![(
                    tr("Text", "Текст").into(),
                    Value::Text(self.history.resolve(id)?.into()),
                )],
                actions: vec![],
            })),
            "copy" | "paste" => {
                let text = self.history.resolve(id)?.to_owned();
                Ok(Outcome::HostOperation(if call.action_id == "copy" {
                    HostOperation::Copy(text)
                } else {
                    HostOperation::Paste(text)
                }))
            }
            _ => Err(RpcError::new(tr(
                "Unknown clipboard command",
                "Неизвестная команда буфера обмена",
            ))),
        }
    }
}

#[cfg(test)]
#[path = "../tests/history/replay.rs"]
mod tests;
