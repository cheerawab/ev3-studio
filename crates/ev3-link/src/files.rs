//! Folder listings returned by LIST_FILES.
//!
//! Format (dev kit §3.3.4, c_com.c `cComGetNameFromScandirList`), one entry per line:
//! - file:   32 hex chars MD5 + space + 8 hex chars size + space + name + `\n`
//! - folder: name + `/` + `\n` (also used for symbolic links; `./` and `../` are included)

use serde::{Deserialize, Serialize};

use crate::error::{LinkError, Result};

/// One entry of a brick folder listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// File or folder name (no trailing slash).
    pub name: String,
    /// `true` for folders (and links, which the firmware lists like folders).
    pub is_dir: bool,
    /// File size in bytes (0 for folders).
    pub size: u32,
    /// Upper-case hex MD5 of the file content (`None` for folders).
    pub md5: Option<String>,
}

impl FileEntry {
    /// `true` for the `.` and `..` entries the firmware always lists.
    pub fn is_dot(&self) -> bool {
        self.is_dir && (self.name == "." || self.name == "..")
    }
}

/// Parse a complete listing. Empty lines are ignored.
pub fn parse_listing(text: &str) -> Result<Vec<FileEntry>> {
    let mut out = Vec::new();
    for line in text.split('\n') {
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_suffix('/') {
            out.push(FileEntry {
                name: name.to_string(),
                is_dir: true,
                size: 0,
                md5: None,
            });
            continue;
        }
        let mut parts = line.splitn(3, ' ');
        let (md5, size, name) = match (parts.next(), parts.next(), parts.next()) {
            (Some(m), Some(s), Some(n)) if m.len() == 32 && s.len() == 8 => (m, s, n),
            _ => return Err(LinkError::Protocol(format!("bad listing line {line:?}"))),
        };
        if !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(LinkError::Protocol(format!(
                "bad MD5 in listing line {line:?}"
            )));
        }
        let size = u32::from_str_radix(size, 16)
            .map_err(|_| LinkError::Protocol(format!("bad size in listing line {line:?}")))?;
        out.push(FileEntry {
            name: name.to_string(),
            is_dir: false,
            size,
            md5: Some(md5.to_ascii_uppercase()),
        });
    }
    Ok(out)
}

/// Format one entry the way the firmware does (used by the mock brick).
pub fn format_entry(entry: &FileEntry) -> String {
    match (&entry.md5, entry.is_dir) {
        (_, true) | (None, _) => format!("{}/\n", entry.name),
        (Some(md5), false) => format!("{md5} {:08X} {}\n", entry.size, entry.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_files_and_folders() {
        let text = "../\n./\nD41D8CD98F00B204E9800998ECF8427E 0000001A my prog.rbf\nsub/\n";
        let e = parse_listing(text).unwrap();
        assert_eq!(e.len(), 4);
        assert!(e[0].is_dot() && e[1].is_dot());
        assert_eq!(e[2].name, "my prog.rbf");
        assert_eq!(e[2].size, 26);
        assert_eq!(
            e[2].md5.as_deref(),
            Some("D41D8CD98F00B204E9800998ECF8427E")
        );
        assert_eq!(
            e[3],
            FileEntry {
                name: "sub".into(),
                is_dir: true,
                size: 0,
                md5: None
            }
        );
        let again: String = e.iter().map(format_entry).collect();
        assert_eq!(again, text);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_listing("hello\n").is_err());
        assert!(parse_listing("XYZ 1 a\n").is_err());
    }
}
