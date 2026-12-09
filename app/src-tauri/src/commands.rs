//! Tauri commands. Thin wrappers: show a native dialog, then call the testable helpers in
//! [`crate::files`] / [`crate::brick`]. Everything that waits (dialogs, disk, brick) runs on a
//! blocking worker thread, never on the main (UI) thread.
//!
//! JavaScript calls them with camelCase argument names (`saveAs`, ...), see
//! `app/src/lib/platform/tauri.ts`. Errors are [`CmdError`] `{ code, detail }`.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};

use crate::brick::{self, BrickState, ConnectInfo, Kind, ScanResult, Status};
use crate::error::{join_error, CmdError};
use crate::brick::Live;
use ev3_link::direct::{ListValue, SystemInfo};
use ev3_link::FileEntry;
use crate::files::{self, OpenedFile, SavedText};

/// Translated dialog texts from the frontend (dialogs are drawn by the OS, so the strings come
/// from the app's i18n table).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DialogText {
    pub title: Option<String>,
    /// Name of the file-type filter, e.g. "EV3 Studio 程式".
    pub filter: Option<String>,
}

impl DialogText {
    fn filter_or(&self, default: &str) -> String {
        self.filter.clone().filter(|f| !f.trim().is_empty()).unwrap_or_else(|| default.to_string())
    }
}

fn dialog<R: Runtime>(app: &AppHandle<R>, ui: &DialogText) -> FileDialogBuilder<R> {
    let mut b = app.dialog().file();
    if let Some(w) = app.get_webview_window("main") {
        b = b.set_parent(&w);
    }
    if let Some(t) = ui.title.clone().filter(|t| !t.trim().is_empty()) {
        b = b.set_title(t);
    }
    b
}

fn to_path(fp: FilePath) -> Result<PathBuf, CmdError> {
    fp.into_path().map_err(|e| CmdError::new("io", e.to_string()))
}

fn start_dir(path: Option<&str>) -> Option<PathBuf> {
    let dir = Path::new(path?).parent()?;
    dir.is_dir().then(|| dir.to_path_buf())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, CmdError> + Send + 'static) -> Result<T, CmdError> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(join_error)?
}

/// Open dialog for `.ev3s` / `.ev3`; returns the file (and the `.ev3s` sidecar) or `None`.
#[tauri::command]
pub async fn open_file(app: AppHandle, ui: Option<DialogText>) -> Result<Option<OpenedFile>, CmdError> {
    let ui = ui.unwrap_or_default();
    blocking(move || {
        let picked = dialog(&app, &ui).add_filter(ui.filter_or("EV3"), &["ev3s", "ev3"]).blocking_pick_file();
        match picked {
            None => Ok(None),
            Some(fp) => files::read_opened(&to_path(fp)?).map(Some),
        }
    })
    .await
}

/// Save program text (+ sidecar). Without a path, or with `saveAs`, a save dialog is shown.
/// Returns `None` when the dialog was cancelled.
#[tauri::command]
pub async fn save_text(
    app: AppHandle,
    path: Option<String>,
    name: String,
    text: String,
    sidecar: Option<String>,
    save_as: bool,
    ui: Option<DialogText>,
) -> Result<Option<SavedText>, CmdError> {
    let ui = ui.unwrap_or_default();
    blocking(move || {
        let path = path.filter(|p| !p.trim().is_empty());
        let target = match (&path, save_as) {
            (Some(p), false) => PathBuf::from(p),
            _ => {
                let mut b = dialog(&app, &ui)
                    .add_filter(ui.filter_or("EV3 Studio"), &["ev3s"])
                    .set_file_name(files::default_file_name(&name, "ev3s"));
                if let Some(dir) = start_dir(path.as_deref()) {
                    b = b.set_directory(dir);
                }
                match b.blocking_save_file() {
                    None => return Ok(None),
                    Some(fp) => files::with_default_ext(to_path(fp)?, "ev3s"),
                }
            }
        };
        files::save_text_to(&target, &text, sidecar.as_deref()).map(Some)
    })
    .await
}

/// Save dialog for an exported `.ev3` or a compiled `.rbf`; returns the written path or `None`.
#[tauri::command]
pub async fn save_binary(app: AppHandle, name: String, bytes: Vec<u8>, ext: String, ui: Option<DialogText>) -> Result<Option<String>, CmdError> {
    let ui = ui.unwrap_or_default();
    if ext != "ev3" && ext != "rbf" {
        return Err(CmdError::new("internal", format!("unknown file type {ext:?}")));
    }
    blocking(move || {
        let default_filter = if ext == "ev3" { "EV3 Lab" } else { "EV3 RBF" };
        let picked = dialog(&app, &ui)
            .add_filter(ui.filter_or(default_filter), &[ext.as_str()])
            .set_file_name(files::default_file_name(&name, &ext))
            .blocking_save_file();
        let Some(fp) = picked else { return Ok(None) };
        let path = files::with_default_ext(to_path(fp)?, &ext);
        files::write_atomic(&path, &bytes)?;
        Ok(Some(path.display().to_string()))
    })
    .await
}

/// Folder picker (the mounted microSD card or any folder), then
/// `<folder>/<project>/<program>.rbf` via `ev3_link::save_to_sd_folder`.
#[tauri::command]
pub async fn save_sd_folder(app: AppHandle, project: String, program: String, rbf: Vec<u8>, ui: Option<DialogText>) -> Result<Option<String>, CmdError> {
    let ui = ui.unwrap_or_default();
    // Report name problems before the student picks a folder.
    ev3_link::names::validate_project_name(&project)?;
    ev3_link::validate_name(&program)?;
    blocking(move || {
        let Some(fp) = dialog(&app, &ui).blocking_pick_folder() else { return Ok(None) };
        let dir = to_path(fp)?;
        let written = ev3_link::save_to_sd_folder(&dir, &project, &program, &rbf)?;
        Ok(Some(written.display().to_string()))
    })
    .await
}

/// Multi-file dialog for the brick font BMPs; the result has 4 slots in `ev3_vm::FONT_FILES`
/// order (`None` = not picked). `None` overall when cancelled.
#[tauri::command]
pub async fn pick_font_files(app: AppHandle, ui: Option<DialogText>) -> Result<Option<Vec<Option<Vec<u8>>>>, CmdError> {
    let ui = ui.unwrap_or_default();
    blocking(move || {
        let Some(picked) = dialog(&app, &ui).add_filter(ui.filter_or("BMP"), &["bmp"]).blocking_pick_files() else {
            return Ok(None);
        };
        let mut read = Vec::new();
        for fp in picked {
            let path = to_path(fp)?;
            let shown = path.display().to_string();
            let len = std::fs::metadata(&path).map_err(|e| CmdError::io(&e, &shown))?.len();
            if len > files::MAX_FONT_BYTES {
                // not a brick font; skip it rather than reading a huge file
                continue;
            }
            let bytes = std::fs::read(&path).map_err(|e| CmdError::io(&e, &shown))?;
            read.push((shown, bytes));
        }
        files::fonts_from_files(&read).map(Some)
    })
    .await
}

/// USB + WiFi (about 4 s) + serial ports (+ the mock brick with `EV3_STUDIO_MOCK_BRICK=1`).
#[tauri::command]
pub async fn brick_scan() -> Result<ScanResult, CmdError> {
    blocking(|| Ok(brick::scan(brick::mock_enabled()))).await
}

/// Connect to a scanned (or typed-in serial) brick.
#[tauri::command]
pub async fn brick_connect(state: State<'_, BrickState>, kind: Kind, id: String) -> Result<ConnectInfo, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.connect(brick::parse_target(kind, &id, brick::mock_enabled())?)).await
}

#[tauri::command]
pub async fn brick_disconnect(state: State<'_, BrickState>) -> Result<(), CmdError> {
    let st = state.inner().clone();
    blocking(move || {
        st.disconnect();
        Ok(())
    })
    .await
}

/// Never waits for a running transfer.
#[tauri::command]
pub fn brick_status(state: State<'_, BrickState>) -> Status {
    state.status()
}

/// Upload `../prjs/<project>/<program>.rbf`, optionally start it; returns the brick path.
#[tauri::command]
pub async fn brick_download_and_run(state: State<'_, BrickState>, project: String, program: String, rbf: Vec<u8>, run: bool) -> Result<String, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.download_and_run(&project, &program, &rbf, run)).await
}

/// The eight ports and the battery, for the live view. `busy` while a download runs.
#[tauri::command]
pub async fn brick_ports(state: State<'_, BrickState>) -> Result<Live, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.ports()).await
}

/// Versions, currents, memory, SD card, volume, sleep timer.
#[tauri::command]
pub async fn brick_info(state: State<'_, BrickState>) -> Result<SystemInfo, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.info()).await
}

/// Bytes of the running program's global variables (null: no program runs).
#[tauri::command]
pub async fn brick_globals(state: State<'_, BrickState>, offset: u32, size: u32) -> Result<Option<Vec<u8>>, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.globals(offset, size)).await
}

/// Length and first items of the running program's lists.
#[tauri::command]
pub async fn brick_lists(state: State<'_, BrickState>, handles: Vec<u16>) -> Result<Vec<Option<ListValue>>, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.lists(&handles)).await
}

/// The LCD (178 x 128 bytes, 1 = dark) or null.
#[tauri::command]
pub async fn brick_screen(state: State<'_, BrickState>) -> Result<Option<Vec<u8>>, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.screen()).await
}

#[tauri::command]
pub async fn brick_sensor_mode(state: State<'_, BrickState>, port: u8, mode: u8) -> Result<f32, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.sensor_mode(port, mode)).await
}

#[tauri::command]
pub async fn brick_files(state: State<'_, BrickState>, path: String) -> Result<Vec<FileEntry>, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.files(&path)).await
}

#[tauri::command]
pub async fn brick_file_read(state: State<'_, BrickState>, path: String) -> Result<Vec<u8>, CmdError> {
    let st = state.inner().clone();
    blocking(move || st.file_read(&path)).await
}

#[tauri::command]
pub async fn brick_file_delete(state: State<'_, BrickState>, path: String) -> Result<(), CmdError> {
    let st = state.inner().clone();
    blocking(move || st.file_delete(&path)).await
}

/// Start a program that is on the brick.
#[tauri::command]
pub async fn brick_run_path(state: State<'_, BrickState>, path: String) -> Result<(), CmdError> {
    let st = state.inner().clone();
    blocking(move || st.run_path(&path)).await
}

#[tauri::command]
pub async fn brick_stop(state: State<'_, BrickState>) -> Result<(), CmdError> {
    let st = state.inner().clone();
    blocking(move || st.stop()).await
}
