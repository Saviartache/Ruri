use crate::ics::{self, Event};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ruri_plugin_sdk::{RpcError, Settings, tr};
use std::fs::File;
use std::io::Read;
use std::time::SystemTime;

const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_FILES: usize = 8;

pub(super) struct Schedule {
    settings: Settings,
    stamps: Vec<(SystemTime, u64)>,
    events: Vec<Event>,
    version: u128,
    pub zone: TimeZone,
}

fn unavailable() -> RpcError {
    RpcError::new(tr(
        "Cannot read calendar files. Use local UTF-8 .ics files up to 4 MiB total.",
        "Не удалось прочитать календари. Укажите локальные файлы .ics в UTF-8 общим размером до 4 МиБ.",
    ))
}

impl Schedule {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            stamps: vec![],
            events: vec![],
            version: 0,
            zone: TimeZone::system(),
        }
    }

    fn option(&self, key: &str) -> &str {
        self.settings.get(key).map_or("", String::as_str)
    }

    pub fn calendar(&self) -> &'static str {
        match self.option("calendar") {
            "Google Calendar" => "https://calendar.google.com/",
            _ => "https://outlook.office.com/calendar/",
        }
    }

    pub fn refresh(&mut self) -> Result<(), RpcError> {
        let names = self
            .option("sources")
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let mut files = Vec::new();
        let mut stamps = Vec::new();
        let mut left = MAX_BYTES;
        for name in names {
            let path = ruri_storage::import_path(name, "ics").ok_or_else(unavailable)?;
            let meta = path.symlink_metadata().map_err(|_| unavailable())?;
            if !meta.is_file() || meta.len() > left || files.len() == MAX_FILES {
                return Err(unavailable());
            }
            left -= meta.len();
            files.push(path);
            stamps.push((meta.modified().map_err(|_| unavailable())?, meta.len()));
        }
        if files.is_empty() {
            return Err(RpcError::new(tr(
                "Add .ics paths in Settings → Plugins → Calendar",
                "Добавьте пути к файлам .ics в разделе «Настройки → Плагины → Календарь»",
            )));
        }
        let zone = TimeZone::system();
        if self.stamps == stamps && self.zone == zone {
            return Ok(());
        }
        let mut events = Vec::new();
        for (path, &(_, size)) in files.into_iter().zip(&stamps) {
            let mut text = String::new();
            File::open(path)
                .and_then(|f| f.take(size + 1).read_to_string(&mut text))
                .map_err(|_| unavailable())?;
            if text.len() as u64 != size {
                return Err(unavailable());
            }
            events.extend(ics::parse(&text, &zone)?);
            if events.len() > ics::MAX_EVENTS {
                return Err(RpcError::new(tr(
                    "Calendar exceeds 4096 events",
                    "В календаре больше 4096 событий",
                )));
            }
        }
        events.sort_by_key(|e| e.start);
        self.events = events;
        self.zone = zone;
        self.stamps = stamps;
        self.version = Timestamp::now().as_nanosecond() as u128;
        Ok(())
    }

    pub fn upcoming(&self, now: i64, meetings: bool) -> impl Iterator<Item = (usize, &Event)> {
        let seconds = match self.option("grace") {
            "Never" => 0,
            "5 minutes" => 300,
            "30 minutes" => 1800,
            "1 hour" => 3600,
            _ => 600,
        };
        let only = meetings || self.option("conference") == "true";
        self.events.iter().enumerate().filter(move |(_, event)| {
            event.end.as_second() >= now - seconds && (!only || event.link.is_some())
        })
    }

    pub fn id(&self, index: usize) -> String {
        format!("{}-{index}", self.version)
    }

    pub fn resolve(&self, id: &str) -> Result<&Event, RpcError> {
        id.split_once('-')
            .filter(|(version, _)| version.parse::<u128>().ok() == Some(self.version))
            .and_then(|(_, index)| self.events.get(index.parse::<usize>().ok()?))
            .ok_or_else(|| {
                RpcError::new(tr(
                    "Calendar changed. Search again.",
                    "Календарь изменился. Повторите поиск.",
                ))
            })
    }
}
