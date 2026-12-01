//! Pure file helpers used by the commands (no dialogs here, so everything is unit-testable).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use ev3_vm::{FONT_FILES, FONT_SIZES};
use serde::Serialize;

use crate::error::CmdError;

/// Suffix of the block-layout sidecar: `prog.ev3s` -> `prog.ev3s.layout.json`.
pub const SIDECAR_SUFFIX: &str = ".layout.json";
/// Largest file `open_file` reads (EV3 projects are a few hundred KB at most).
pub const MAX_OPEN_BYTES: u64 = 32 * 1024 * 1024;
/// Largest font bitmap read by `pick_font_files`.
pub const MAX_FONT_BYTES: u64 = 4 * 1024 * 1024;
/// Extensions the app knows; a default file name ending in one of them gets it replaced.
const KNOWN_EXTS: [&str; 3] = ["ev3s", "ev3", "rbf"];

/// Result of `open_file` (bytes travel as a JSON number array).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenedFile {
    pub name: String,
    pub path: String,
    pub bytes: Vec<u8>,
    /// Text of `<path>.layout.json` (only for `.ev3s` files, only if it exists and is UTF-8).
    pub sidecar: Option<String>,
}

/// Result of `save_text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedText {
    pub name: String,
    pub path: String,
}

/// `<path>.layout.json`
pub fn sidecar_path(path: &Path) -> PathBuf {
    let mut s: OsString = path.as_os_str().to_owned();
    s.push(SIDECAR_SUFFIX);
    PathBuf::from(s)
}

/// File name for display (`/a/b/fishing.ev3s` -> `fishing.ev3s`).
pub fn display_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Case-insensitive extension test.
pub fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext))
}

/// Append `.ext` when the chosen path has no extension at all (some save dialogs do not add it).
pub fn with_default_ext(path: PathBuf, ext: &str) -> PathBuf {
    if path.extension().is_some() {
        return path;
    }
    let mut s = path.into_os_string();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

/// Suggested name for a save dialog: folders stripped, a known extension replaced by `ext`,
/// `ext` appended otherwise (`"fishing.ev3s"`, `"ev3"` -> `"fishing.ev3"`).
pub fn default_file_name(name: &str, ext: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let mut stem = base;
    if let Some((s, e)) = base.rsplit_once('.') {
        if KNOWN_EXTS.iter().any(|k| k.eq_ignore_ascii_case(e)) {
            stem = s;
        }
    }
    let stem = stem.trim();
    let stem = if stem.is_empty() { "untitled" } else { stem };
    format!("{stem}.{ext}")
}

/// Read a file picked in the open dialog (+ its sidecar for `.ev3s`).
pub fn read_opened(path: &Path) -> Result<OpenedFile, CmdError> {
    let shown = path.display().to_string();
    let meta = std::fs::metadata(path).map_err(|e| CmdError::io(&e, &shown))?;
    if !meta.is_file() {
        return Err(CmdError::new("not_a_file", shown));
    }
    if meta.len() > MAX_OPEN_BYTES {
        return Err(CmdError::new("too_large", format!("{shown}: {} bytes", meta.len())));
    }
    let bytes = std::fs::read(path).map_err(|e| CmdError::io(&e, &shown))?;
    let sidecar = if has_ext(path, "ev3s") { std::fs::read_to_string(sidecar_path(path)).ok() } else { None };
    Ok(OpenedFile { name: display_name(path), path: shown, bytes, sidecar })
}

/// Write via a temporary file in the same folder and rename it over the target, so a crash or a
/// full disk never leaves a half-written program behind.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), CmdError> {
    let shown = path.display().to_string();
    let mut tmp: OsString = path.as_os_str().to_owned();
    tmp.push(".tmp~");
    let tmp = PathBuf::from(tmp);
    if let Err(e) = std::fs::write(&tmp, data) {
        let _ = std::fs::remove_file(&tmp);
        return Err(CmdError::io(&e, &shown));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        // Some network / FAT volumes refuse the rename: fall back to a direct write.
        return std::fs::write(path, data).map_err(|_| CmdError::io(&e, &shown));
    }
    Ok(())
}

/// Save program text and, when given, the layout sidecar next to it.
pub fn save_text_to(path: &Path, text: &str, sidecar: Option<&str>) -> Result<SavedText, CmdError> {
    write_atomic(path, text.as_bytes())?;
    if let Some(s) = sidecar {
        write_atomic(&sidecar_path(path), s.as_bytes())?;
    }
    Ok(SavedText { name: display_name(path), path: path.display().to_string() })
}

/// Match picked files to the four brick font slots by file name (case-insensitive), in
/// `ev3_vm::FONT_FILES` order. Unmatched slots are `None`; unknown files are ignored.
pub fn match_font_files(files: &[(String, Vec<u8>)]) -> Vec<Option<Vec<u8>>> {
    FONT_FILES
        .iter()
        .map(|want| {
            // the file name after the last '/' or '\\' (paths may come from Windows or Unix)
            files
                .iter()
                .find(|(name, _)| name.rsplit(['/', '\\']).next().unwrap_or(name).eq_ignore_ascii_case(want))
                .map(|(_, b)| b.clone())
        })
        .collect()
}

/// Header check of a brick font BMP for slot `index` (the VM's loader does the full decode):
/// 24/32-bit uncompressed, big enough for 16 x 6 glyph cells of that font.
pub fn check_font_bmp(index: usize, data: &[u8]) -> Result<(), CmdError> {
    let file = FONT_FILES[index];
    let bad = |why: &str| CmdError::new("font_invalid", format!("{file}: {why}"));
    let u16_at = |i: usize| u16::from_le_bytes([data[i], data[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    if data.len() < 54 || &data[0..2] != b"BM" {
        return Err(bad("not a BMP file"));
    }
    let bw = u32_at(18) as i32;
    let bh = (u32_at(22) as i32).unsigned_abs() as i32;
    let bpp = u16_at(28);
    let comp = u32_at(30);
    if bpp != 24 && bpp != 32 {
        return Err(bad(&format!("{bpp}-bit BMP (need 24 or 32 bit)")));
    }
    if comp != 0 && !(comp == 3 && bpp == 32) {
        return Err(bad("compressed BMP"));
    }
    let (w, h) = FONT_SIZES[index];
    let (w, h) = (w as i32, h as i32);
    let cell = (w + 7) / 8 * 8;
    if bw < 15 * cell + w || bh < 6 * h {
        return Err(bad(&format!("{bw}x{bh} pixels, expected at least {}x{}", 15 * cell + w, 6 * h)));
    }
    Ok(())
}

/// Picked font files -> the four slots, each matched file header-checked.
pub fn fonts_from_files(files: &[(String, Vec<u8>)]) -> Result<Vec<Option<Vec<u8>>>, CmdError> {
    let slots = match_font_files(files);
    for (i, slot) in slots.iter().enumerate() {
        if let Some(b) = slot {
            check_font_bmp(i, b)?;
        }
    }
    Ok(slots)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ev3studio-app-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Minimal 24-bit BMP header (+ zeroed pixels) of the given size.
    fn bmp(w: u32, h: u32, bpp: u16) -> Vec<u8> {
        let stride = (w * u32::from(bpp) / 8).div_ceil(4) * 4;
        let mut v = vec![0u8; 54 + (stride * h) as usize];
        v[0..2].copy_from_slice(b"BM");
        v[10..14].copy_from_slice(&54u32.to_le_bytes());
        v[14..18].copy_from_slice(&40u32.to_le_bytes());
        v[18..22].copy_from_slice(&w.to_le_bytes());
        v[22..26].copy_from_slice(&h.to_le_bytes());
        v[26..28].copy_from_slice(&1u16.to_le_bytes());
        v[28..30].copy_from_slice(&bpp.to_le_bytes());
        v
    }

    #[test]
    fn sidecar_and_names() {
        assert_eq!(sidecar_path(Path::new("/x/fishing.ev3s")), PathBuf::from("/x/fishing.ev3s.layout.json"));
        assert_eq!(display_name(Path::new("/x/y/釣魚.ev3s")), "釣魚.ev3s");
        assert!(has_ext(Path::new("a.EV3S"), "ev3s"));
        assert!(!has_ext(Path::new("a.ev3"), "ev3s"));
        assert_eq!(with_default_ext(PathBuf::from("/x/prog"), "ev3s"), PathBuf::from("/x/prog.ev3s"));
        assert_eq!(with_default_ext(PathBuf::from("/x/prog.txt"), "ev3s"), PathBuf::from("/x/prog.txt"));
    }

    #[test]
    fn default_names_replace_known_extensions() {
        assert_eq!(default_file_name("fishing.ev3s", "ev3"), "fishing.ev3");
        assert_eq!(default_file_name("fishing", "rbf"), "fishing.rbf");
        assert_eq!(default_file_name("my.robot", "ev3s"), "my.robot.ev3s");
        assert_eq!(default_file_name("/a/b/dino.EV3", "ev3s"), "dino.ev3s");
        assert_eq!(default_file_name("C:\\x\\hello.ev3s", "ev3s"), "hello.ev3s");
        assert_eq!(default_file_name("  ", "ev3s"), "untitled.ev3s");
    }

    #[test]
    fn open_reads_sidecar_only_for_ev3s() {
        let d = tmp_dir("open");
        let p = d.join("prog.ev3s");
        std::fs::write(&p, "print(1)\n").unwrap();
        let f = read_opened(&p).unwrap();
        assert_eq!((f.name.as_str(), f.bytes.as_slice(), f.sidecar.as_deref()), ("prog.ev3s", &b"print(1)\n"[..], None));
        std::fs::write(sidecar_path(&p), "{\"stacks\":{}}").unwrap();
        assert_eq!(read_opened(&p).unwrap().sidecar.as_deref(), Some("{\"stacks\":{}}"));
        let e = d.join("proj.ev3");
        std::fs::write(&e, b"PK\x03\x04").unwrap();
        std::fs::write(sidecar_path(&e), "{}").unwrap();
        assert_eq!(read_opened(&e).unwrap().sidecar, None);
        assert_eq!(read_opened(&d.join("missing.ev3s")).unwrap_err().code, "not_found");
        assert_eq!(read_opened(&d).unwrap_err().code, "not_a_file");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn save_writes_text_and_sidecar_atomically() {
        let d = tmp_dir("save");
        let p = d.join("a.ev3s");
        let r = save_text_to(&p, "x = 1\n", Some("{\"stacks\":{}}")).unwrap();
        assert_eq!(r, SavedText { name: "a.ev3s".into(), path: p.display().to_string() });
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "x = 1\n");
        assert_eq!(std::fs::read_to_string(sidecar_path(&p)).unwrap(), "{\"stacks\":{}}");
        // overwrite; without a sidecar the old one is left alone
        save_text_to(&p, "x = 2\n", None).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "x = 2\n");
        assert!(sidecar_path(&p).exists());
        let leftovers: Vec<_> = std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().ends_with('~')).collect();
        assert!(leftovers.is_empty(), "temporary files left: {leftovers:?}");
        let e = save_text_to(&d.join("no/such/dir/a.ev3s"), "x", None).unwrap_err();
        assert_eq!(e.code, "not_found");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn font_files_match_by_name_in_vm_order() {
        let files = vec![
            ("/fonts/small_font.bmp".to_string(), vec![4]),
            ("C:\\fonts\\BRICK_FONT_LARGE.BMP".to_string(), vec![3]),
            ("/fonts/brick_font_2011_v1.3-regular.bmp".to_string(), vec![1]),
            ("/fonts/readme.txt".to_string(), vec![9]),
        ];
        assert_eq!(match_font_files(&files), vec![Some(vec![1]), None, Some(vec![3]), Some(vec![4])]);
        assert_eq!(match_font_files(&[]), vec![None, None, None, None]);
    }

    #[test]
    fn font_headers_are_checked() {
        // normal font 8x9: needs 15*8+8 = 128 x 54
        assert!(check_font_bmp(0, &bmp(128, 54, 24)).is_ok());
        assert!(check_font_bmp(0, &bmp(128, 54, 32)).is_ok());
        assert_eq!(check_font_bmp(0, &bmp(100, 54, 24)).unwrap_err().code, "font_invalid");
        assert!(check_font_bmp(0, &bmp(128, 54, 8)).unwrap_err().detail.contains("8-bit"));
        assert!(check_font_bmp(2, &bmp(128, 54, 24)).is_err(), "large font needs 256 x 96");
        assert!(check_font_bmp(2, &bmp(256, 96, 24)).is_ok());
        assert!(check_font_bmp(3, b"not a bitmap").is_err());
        let picked = vec![("brick_font_LARGE.bmp".to_string(), bmp(10, 10, 24))];
        assert!(fonts_from_files(&picked).unwrap_err().detail.starts_with("brick_font_LARGE.bmp"));
        // tiny font 5x7: 15*8+5 = 125 x 42
        assert!(check_font_bmp(3, &bmp(124, 42, 24)).is_err());
        let picked = vec![("small_font.bmp".to_string(), bmp(125, 42, 24))];
        assert_eq!(fonts_from_files(&picked).unwrap().iter().filter(|s| s.is_some()).count(), 1);
    }
}
