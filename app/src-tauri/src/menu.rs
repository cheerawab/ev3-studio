//! Native macOS menu bar.
//!
//! The web view describes the menu (translated labels, accelerators, check marks) as a
//! [`MenuSpec`] and calls [`set_menu`] whenever the language, editor mode or theme changes. A
//! click on an app item is sent back to the web view as the `menu` event with the item id; the
//! system items (about, hide, quit, cut/copy/paste, minimize, full screen …) are macOS
//! predefined items and work without the web view.
//!
//! Other platforms keep the window without a menu bar (the toolbar has every action).

use serde::Deserialize;

/// One top-level menu.
#[derive(Debug, Deserialize)]
pub struct MenuSpec {
    pub label: String,
    pub items: Vec<ItemSpec>,
    /// "window" / "help": registered as the macOS Window / Help menu.
    #[serde(default)]
    pub role: Option<String>,
}

/// One entry of a menu.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ItemSpec {
    /// App action: emitted as the `menu` event with `id`.
    Item {
        id: String,
        label: String,
        #[serde(default)]
        accel: Option<String>,
        #[serde(default = "yes")]
        enabled: bool,
    },
    /// App action with a check mark.
    Check {
        id: String,
        label: String,
        checked: bool,
        #[serde(default)]
        accel: Option<String>,
    },
    Separator,
    /// macOS predefined item: about, services, hide, hide_others, show_all, quit, cut, copy,
    /// paste, select_all, minimize, zoom, fullscreen, close_window.
    System {
        name: String,
        #[serde(default)]
        label: Option<String>,
    },
    Submenu {
        label: String,
        items: Vec<ItemSpec>,
    },
}

fn yes() -> bool {
    true
}

/// Replaces the app menu (macOS only; a no-op elsewhere).
#[tauri::command]
pub fn set_menu(app: tauri::AppHandle, spec: Vec<MenuSpec>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        mac::apply(&app, &spec).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, spec);
        Ok(())
    }
}

/// Forwards clicks on app items to the web view.
pub fn on_menu_event(app: &tauri::AppHandle, event: tauri::menu::MenuEvent) {
    use tauri::Emitter;
    let _ = app.emit("menu", event.id().0.clone());
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{ItemSpec, MenuSpec};
    use tauri::menu::{AboutMetadata, CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
    use tauri::{AppHandle, Wry};

    type R = Wry;

    pub fn apply(app: &AppHandle, spec: &[MenuSpec]) -> tauri::Result<()> {
        let menu = Menu::new(app)?;
        for m in spec {
            let sub = Submenu::new(app, &m.label, true)?;
            fill(app, &sub, &m.items)?;
            menu.append(&sub)?;
            match m.role.as_deref() {
                Some("window") => sub.set_as_windows_menu_for_nsapp()?,
                Some("help") => sub.set_as_help_menu_for_nsapp()?,
                _ => {}
            }
        }
        app.set_menu(menu)?;
        Ok(())
    }

    fn fill(app: &AppHandle, sub: &Submenu<R>, items: &[ItemSpec]) -> tauri::Result<()> {
        for it in items {
            match it {
                ItemSpec::Item { id, label, accel, enabled } => {
                    sub.append(&MenuItem::with_id(app, id.as_str(), label, *enabled, accel.as_deref())?)?
                }
                ItemSpec::Check { id, label, checked, accel } => {
                    sub.append(&CheckMenuItem::with_id(app, id.as_str(), label, true, *checked, accel.as_deref())?)?
                }
                ItemSpec::Separator => sub.append(&PredefinedMenuItem::separator(app)?)?,
                ItemSpec::System { name, label } => {
                    if let Some(item) = system(app, name, label.as_deref())? {
                        sub.append(&item as &dyn IsMenuItem<R>)?;
                    }
                }
                ItemSpec::Submenu { label, items } => {
                    let child = Submenu::new(app, label, true)?;
                    fill(app, &child, items)?;
                    sub.append(&child)?;
                }
            }
        }
        Ok(())
    }

    fn system(app: &AppHandle, name: &str, label: Option<&str>) -> tauri::Result<Option<PredefinedMenuItem<R>>> {
        Ok(Some(match name {
            "about" => {
                let info = app.package_info();
                PredefinedMenuItem::about(
                    app,
                    label,
                    Some(AboutMetadata {
                        name: Some(info.name.clone()),
                        version: Some(info.version.to_string()),
                        ..Default::default()
                    }),
                )?
            }
            "services" => PredefinedMenuItem::services(app, label)?,
            "hide" => PredefinedMenuItem::hide(app, label)?,
            "hide_others" => PredefinedMenuItem::hide_others(app, label)?,
            "show_all" => PredefinedMenuItem::show_all(app, label)?,
            "quit" => PredefinedMenuItem::quit(app, label)?,
            "cut" => PredefinedMenuItem::cut(app, label)?,
            "copy" => PredefinedMenuItem::copy(app, label)?,
            "paste" => PredefinedMenuItem::paste(app, label)?,
            "select_all" => PredefinedMenuItem::select_all(app, label)?,
            "minimize" => PredefinedMenuItem::minimize(app, label)?,
            "zoom" => PredefinedMenuItem::maximize(app, label)?,
            "fullscreen" => PredefinedMenuItem::fullscreen(app, label)?,
            "close_window" => PredefinedMenuItem::close_window(app, label)?,
            _ => return Ok(None),
        }))
    }
}
