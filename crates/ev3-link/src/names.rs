//! Project / program name rules, brick paths, and "save to SD card folder".
//!
//! Limits come from the firmware source:
//! - `vmNAMESIZE` = 32 (name without extension, incl. NUL) -> at most 31 characters;
//! - `vmFILENAMESIZE` = 120 (full path incl. NUL);
//! - `ValidChars[]`/`vmCHARSET_FILENAME` (lms2012.c): letters, digits, space, `-`, `_`
//!   (plus `.`, `/`, `~` which are path syntax, so not allowed inside a name);
//! - c_com.c copies BEGIN_DOWNLOAD paths into a 60-byte stack buffer (`Folder[60]`) and
//!   truncates DELETE_FILE paths to 59 characters, so paths sent in system commands are
//!   kept at most [`MAX_SYSCMD_PATH_LEN`] bytes.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{LinkError, Result};

/// Longest project or program name (characters, all ASCII).
pub const MAX_NAME_LEN: usize = 31;
/// Full brick file names must be shorter than this (`vmFILENAMESIZE`, includes the NUL).
pub const MAX_BRICK_FILENAME: usize = 120;
/// Longest path this crate puts into a system command (see module docs).
pub const MAX_SYSCMD_PATH_LEN: usize = 59;
/// Project folder as seen from the VM's working directory `/home/root/lms2012/sys`.
pub const PROJECTS_DIR: &str = "../prjs";
/// Extension of compiled programs.
pub const RBF_EXT: &str = ".rbf";
/// Folder names under `../prjs` that the firmware uses itself.
pub const RESERVED_PROJECT_NAMES: [&str; 4] =
    ["BrkProg_SAVE", "BrkDL_SAVE", "SD_Card", "USB_Stick"];

/// Why a name was rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NameError {
    /// Empty name.
    Empty,
    /// Longer than `max` characters.
    TooLong {
        /// Actual length.
        len: usize,
        /// Allowed maximum.
        max: usize,
    },
    /// Character the brick does not accept in file names.
    InvalidChar(char),
    /// Leading or trailing space.
    EdgeSpace,
    /// Folder name the firmware uses itself.
    Reserved(String),
    /// The resulting brick path would be too long.
    PathTooLong {
        /// The path.
        path: String,
        /// Allowed maximum.
        max: usize,
    },
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NameError::Empty => write!(f, "name is empty"),
            NameError::TooLong { len, max } => {
                write!(f, "name has {len} characters, at most {max} allowed")
            }
            NameError::InvalidChar(c) => write!(
                f,
                "character {c:?} is not allowed (use A-Z, a-z, 0-9, space, '-' or '_')"
            ),
            NameError::EdgeSpace => write!(f, "name must not start or end with a space"),
            NameError::Reserved(n) => write!(f, "{n:?} is a folder the brick uses itself"),
            NameError::PathTooLong { path, max } => {
                write!(
                    f,
                    "brick path {path:?} is longer than {max} bytes; use shorter names"
                )
            }
        }
    }
}

impl std::error::Error for NameError {}

fn valid_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ' '
}

/// Check a project or program name (without extension).
pub fn validate_name(name: &str) -> std::result::Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if let Some(c) = name.chars().find(|&c| !valid_char(c)) {
        return Err(NameError::InvalidChar(c));
    }
    if name.len() > MAX_NAME_LEN {
        return Err(NameError::TooLong {
            len: name.len(),
            max: MAX_NAME_LEN,
        });
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Err(NameError::EdgeSpace);
    }
    Ok(())
}

/// Check a project folder name (a name that is not one of [`RESERVED_PROJECT_NAMES`]).
pub fn validate_project_name(project: &str) -> std::result::Result<(), NameError> {
    validate_name(project)?;
    if RESERVED_PROJECT_NAMES
        .iter()
        .any(|r| r.eq_ignore_ascii_case(project))
    {
        return Err(NameError::Reserved(project.to_string()));
    }
    Ok(())
}

/// `../prjs/<project>` (no trailing slash).
pub fn project_dir(project: &str) -> std::result::Result<String, NameError> {
    validate_project_name(project)?;
    Ok(format!("{PROJECTS_DIR}/{project}"))
}

/// `../prjs/<project>/<program>.rbf`, checked against [`MAX_SYSCMD_PATH_LEN`].
pub fn program_path(project: &str, program: &str) -> std::result::Result<String, NameError> {
    validate_project_name(project)?;
    validate_name(program)?;
    let path = format!("{PROJECTS_DIR}/{project}/{program}{RBF_EXT}");
    if path.len() > MAX_SYSCMD_PATH_LEN {
        return Err(NameError::PathTooLong {
            path,
            max: MAX_SYSCMD_PATH_LEN,
        });
    }
    Ok(path)
}

/// Write `<dir>/<project>/<program>.rbf` on a local file system (e.g. a mounted microSD
/// card chosen by the user). The project folder is created if needed; the file is never
/// written at the root of `dir`, because the brick menu does not show `.rbf` files there.
///
/// `dir` itself must already exist. Returns the written path.
pub fn save_to_sd_folder(dir: &Path, project: &str, program: &str, rbf: &[u8]) -> Result<PathBuf> {
    validate_project_name(project)?;
    validate_name(program)?;
    if !dir.is_dir() {
        return Err(LinkError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} is not an existing folder", dir.display()),
        )));
    }
    let project_dir = dir.join(project);
    match std::fs::create_dir(&project_dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && project_dir.is_dir() => {}
        Err(e) => return Err(LinkError::Io(e)),
    }
    let file = project_dir.join(format!("{program}{RBF_EXT}"));
    std::fs::write(&file, rbf)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_typical_names() {
        for n in ["Robot", "my_prog-2", "Line Follower", "A", &"x".repeat(31)] {
            assert_eq!(validate_name(n), Ok(()), "{n}");
        }
    }

    #[test]
    fn rejects_bad_names() {
        assert_eq!(validate_name(""), Err(NameError::Empty));
        assert_eq!(validate_name("a/b"), Err(NameError::InvalidChar('/')));
        assert_eq!(validate_name(".."), Err(NameError::InvalidChar('.')));
        assert_eq!(validate_name("a\\b"), Err(NameError::InvalidChar('\\')));
        assert_eq!(validate_name("prog.rbf"), Err(NameError::InvalidChar('.')));
        assert_eq!(validate_name("機器人"), Err(NameError::InvalidChar('機')));
        assert_eq!(validate_name(" a"), Err(NameError::EdgeSpace));
        assert_eq!(
            validate_name(&"x".repeat(32)),
            Err(NameError::TooLong { len: 32, max: 31 })
        );
        assert_eq!(
            validate_project_name("sd_card"),
            Err(NameError::Reserved("sd_card".into()))
        );
    }

    #[test]
    fn program_paths() {
        assert_eq!(
            program_path("Demo", "hello").unwrap(),
            "../prjs/Demo/hello.rbf"
        );
        assert_eq!(project_dir("Demo").unwrap(), "../prjs/Demo");
        // 8 + 23 + 1 + 23 + 4 = 59 -> ok; one more character -> too long
        let p = "p".repeat(23);
        assert!(program_path(&p, &"q".repeat(23)).is_ok());
        assert!(matches!(
            program_path(&p, &"q".repeat(24)),
            Err(NameError::PathTooLong { max: 59, .. })
        ));
    }
}
