//! Stand-in used while developing on other systems. Tapeshot itself is for Windows.

use crate::{
    naming::{Line, Thing, Window},
    watch::{Area, Scene},
};
use std::path::{Path, PathBuf};

pub fn screenshots_folder() -> Option<PathBuf> {
    std::env::var_os("TAPESHOT_FOLDER").map(PathBuf::from)
}

pub fn front_window() -> Option<Window> {
    let v = std::env::var("TAPESHOT_WINDOW").ok()?;
    let (exe, title) = v.split_once('|')?;
    Some(Window { exe: exe.into(), title: title.into() })
}

pub fn is_capturing() -> bool {
    false
}

pub fn mouse() -> ((i32, i32), bool) {
    ((0, 0), false)
}

pub fn scene_under(area: Area) -> Scene {
    Scene { window: front_window(), area: Some(area), detail: false }
}

pub fn desktop_things(_: Area) -> Vec<Thing> {
    Vec::new()
}

pub fn read_text(_: &Path) -> Vec<Vec<Line>> {
    Vec::new()
}

pub fn reveal(_: &Path) {}

pub fn show_quietly(w: &tauri::WebviewWindow) {
    let _ = w.show();
}

pub fn hide(w: &tauri::WebviewWindow) {
    let _ = w.hide();
}
