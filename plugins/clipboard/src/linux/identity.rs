use crate::Options;
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ProcessIdentity {
    Excluded,
    Identified,
    Unknown,
}

impl ProcessIdentity {
    pub(super) fn from_proc(options: &Options, exe: Option<&Path>, comm: Option<&str>) -> Self {
        let name = exe.and_then(Path::file_name).and_then(|s| s.to_str());
        // Under emulation exe can identify the interpreter. The thread name
        // may veto capture but cannot establish the process identity alone.
        if comm.is_some_and(|s| !options.allows(s)) || name.is_some_and(|s| !options.allows(s)) {
            Self::Excluded
        } else if name.is_some() {
            Self::Identified
        } else {
            Self::Unknown
        }
    }
}
