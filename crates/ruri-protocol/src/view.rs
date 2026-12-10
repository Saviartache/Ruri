use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Only host-provided symbols can appear in the launcher.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Icon {
    File,
    Folder,
    Search,
    Plugin,
    Command,
    Document,
    Table,
    Person,
}

/// The first entry in an action list is the primary one.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub confirm: bool,
}

impl Action {
    /// Create an action requiring an explicit click or keystroke.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            confirm: false,
        }
    }
}

/// IDs are stable within the originating plugin. The host supplies its identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchResult {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    pub icon: Icon,
    pub score: f32,
    pub actions: Vec<Action>,
    pub metadata: Option<serde_json::Value>,
    pub group: Option<String>,
}

/// Lossless, platform-local representation, separate from display text.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NativePath(#[cfg(unix)] Vec<u8>, #[cfg(windows)] Vec<u16>);

impl NativePath {
    /// Preserve non-UTF-8 names and isolated UTF-16 surrogates.
    pub fn from_path(path: &Path) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            Self(path.as_os_str().as_bytes().to_vec())
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            Self(path.as_os_str().encode_wide().collect())
        }
    }

    /// Reconstruct the native path on the same operating system.
    pub fn into_path(self) -> PathBuf {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(self.0).into()
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&self.0).into()
        }
    }
}

/// The exhaustive set of operations a plugin may ask the host to perform.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostOperation {
    OpenPath(NativePath),
    RevealPath(NativePath),
    Copy(String),
    Paste(String),
}

impl HostOperation {
    /// Required capability of the authenticated source manifest.
    pub fn permission(&self) -> crate::Permission {
        match self {
            Self::OpenPath(_) => crate::Permission::OpenPath,
            Self::RevealPath(_) => crate::Permission::RevealPath,
            Self::Copy(_) => crate::Permission::ClipboardWrite,
            Self::Paste(_) => crate::Permission::Paste,
        }
    }
}

/// Exact numbers travel as decimal strings, never floating point.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    Null,
    Text(String),
    Integer(String),
    Decimal(String),
    Date(String),
    Link(String),
    Binary(Vec<u8>),
    List(Vec<String>),
}

/// Schema for a bounded table page.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnType {
    Text,
    Integer,
    Decimal,
    Date,
    Binary,
}

/// A row remains addressable even when two rows have equal values.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TableRow {
    pub id: String,
    pub cells: Vec<Value>,
}

/// Controls shared between settings and interactive forms.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Multiline,
    Password,
    Number,
    Toggle,
    Checkbox,
    Select(Vec<String>),
}

/// A password field is transient and forbidden in persisted settings.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub on_change: bool,
}

/// Semantic pages. The cursor identifies the next page, replacing the current one.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum View {
    List {
        id: String,
        title: String,
        items: Vec<SearchResult>,
        cursor: Option<String>,
    },
    Detail {
        id: String,
        title: String,
        fields: Vec<(String, Value)>,
        actions: Vec<Action>,
    },
    Form {
        id: String,
        title: String,
        fields: Vec<Field>,
        actions: Vec<Action>,
    },
    Table {
        id: String,
        title: String,
        columns: Vec<(String, ColumnType)>,
        rows: Vec<TableRow>,
        actions: Vec<Action>,
        cursor: Option<String>,
    },
}
