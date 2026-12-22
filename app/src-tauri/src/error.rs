//! Errors returned to the frontend.
//!
//! Every command fails with a [`CmdError`] `{ code, detail }`. The frontend
//! (`app/src/lib/platform/tauri.ts`) turns `code` into a translated, student-friendly text
//! via `t('desktop.err.<code>', { detail })`; `detail` is a short English technical note
//! (file name, OS error, brick status) that is shown inside that text.

use std::fmt;
use std::io::ErrorKind;

use ev3_link::{LinkError, NameError};
use serde::Serialize;

/// Error value of every command (serialized as `{ "code": "...", "detail": "..." }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CmdError {
    /// Stable machine-readable code; the i18n key is `desktop.err.<code>`.
    pub code: String,
    /// Technical detail (English), may be empty.
    pub detail: String,
}

impl CmdError {
    /// New error with a code and a detail.
    pub fn new(code: &str, detail: impl Into<String>) -> Self {
        Self { code: code.to_string(), detail: detail.into() }
    }

    /// Error for a local file operation (`what` = file path shown to the user).
    pub fn io(e: &std::io::Error, what: &str) -> Self {
        let code = match e.kind() {
            ErrorKind::NotFound => "not_found",
            ErrorKind::PermissionDenied => "permission",
            ErrorKind::ReadOnlyFilesystem => "read_only",
            ErrorKind::StorageFull => "disk_full",
            _ => "io",
        };
        Self::new(code, format!("{what}: {e}"))
    }
}

impl fmt::Display for CmdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.detail.is_empty() {
            write!(f, "{}", self.code)
        } else {
            write!(f, "{}: {}", self.code, self.detail)
        }
    }
}

impl std::error::Error for CmdError {}

impl From<NameError> for CmdError {
    fn from(e: NameError) -> Self {
        LinkError::from(e).into()
    }
}

impl From<LinkError> for CmdError {
    fn from(e: LinkError) -> Self {
        let (code, detail) = e.code_detail();
        Self::new(code, detail)
    }
}

/// Error of a background task that panicked or was cancelled.
pub fn join_error(e: impl fmt::Display) -> CmdError {
    CmdError::new("internal", e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ev3_link::SystemStatus;

    #[test]
    fn link_errors_get_stable_codes() {
        assert_eq!(CmdError::from(LinkError::Timeout).code, "timeout");
        let busy = LinkError::Io(std::io::Error::new(ErrorKind::AddrInUse, "in use"));
        assert_eq!(CmdError::from(busy).code, "wifi_port_busy");
        let full = LinkError::System { command: 0x92, status: SystemStatus::SizeError };
        assert_eq!(CmdError::from(full).code, "brick_full");
        let e = CmdError::from(LinkError::ProgramNotLoaded { path: "../prjs/A/b.rbf".into() });
        assert_eq!((e.code.as_str(), e.detail.as_str()), ("program_not_loaded", "../prjs/A/b.rbf"));
    }

    #[test]
    fn name_errors_carry_the_offending_part() {
        let e = CmdError::from(LinkError::InvalidName(NameError::InvalidChar('釣')));
        assert_eq!((e.code.as_str(), e.detail.as_str()), ("name_char", "釣"));
        let e = CmdError::from(NameError::TooLong { len: 40, max: 31 });
        assert_eq!((e.code.as_str(), e.detail.as_str()), ("name_too_long", "31"));
    }

    #[test]
    fn serializes_as_code_and_detail() {
        let v = serde_json::to_value(CmdError::new("io", "x")).unwrap();
        assert_eq!(v, serde_json::json!({ "code": "io", "detail": "x" }));
    }
}
