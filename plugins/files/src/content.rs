use crate::index::{Body, Record};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const LIMIT: u64 = 64 * 1024;
const EXTENSIONS: &[&str] = &[
    "txt", "md", "rst", "csv", "tsv", "json", "xml", "html", "css", "js", "ts", "rs", "py", "toml",
    "yaml", "yml", "sql", "cpp", "c", "h", "cs", "java", "go", "ps1",
];

impl Record {
    pub fn with_content(mut self, enabled: bool) -> Self {
        if enabled && text_file(&self.path) {
            self.body = if !self.folder && self.size <= LIMIT {
                read(&self.path).map_or(Body::Remove, Body::Text)
            } else {
                Body::Remove
            };
        }
        self
    }
}

fn text_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

fn read(path: &Path) -> Option<String> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut text = String::with_capacity(meta.len() as usize);
    file.take(LIMIT + 1).read_to_string(&mut text).ok()?;
    (text.len() <= LIMIT as usize && !text.contains('\0')).then(|| text.to_lowercase())
}
