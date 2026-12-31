#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod naming;
mod store;
#[cfg(windows)]
#[path = "system_windows.rs"]
mod system;
#[cfg(not(windows))]
#[path = "system_other.rs"]
mod system;
mod watch;

use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        mpsc::{channel, Receiver, Sender},
        Mutex, MutexGuard,
    },
    thread,
};
use store::{Corner, Entry, Settings, Store};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

const CARD_WIDTH: f64 = 372.0;

struct App {
    store: Mutex<Store>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    found: Sender<PathBuf>,
}

type Shared<'a> = State<'a, App>;
type Reply<T> = Result<T, String>;

impl App {
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Shot {
    #[serde(flatten)]
    entry: Entry,
    path: PathBuf,
    /// Name without the extension, for the label.
    name: String,
    named: bool,
    exists: bool,
}

impl From<Entry> for Shot {
    fn from(entry: Entry) -> Self {
        let path = entry.path();
        Self { name: store::stem(&entry.current), named: entry.current != entry.original, exists: path.is_file(), path, entry }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Overview {
    settings: Settings,
    start_with_windows: bool,
    screenshots_folder: Option<PathBuf>,
    history: Vec<Shot>,
}

#[tauri::command]
fn overview(app: AppHandle, state: Shared) -> Overview {
    let store = state.store();
    Overview {
        settings: store.settings.clone(),
        start_with_windows: app.autolaunch().is_enabled().unwrap_or(false),
        screenshots_folder: system::screenshots_folder(),
        history: store.history.iter().cloned().map(Shot::from).collect(),
    }
}

#[tauri::command]
fn save_settings(app: AppHandle, state: Shared, settings: Settings) -> Reply<()> {
    let folders_changed = {
        let mut store = state.store();
        let changed = store.settings.folders != settings.folders;
        store.save_settings(settings).map_err(|e| e.to_string())?;
        changed
    };
    if folders_changed {
        start_watching(&app);
    }
    sync_tray(&app);
    let _ = app.emit("changed", ());
    Ok(())
}

#[tauri::command]
fn start_with_windows(app: AppHandle, on: bool) -> Reply<()> {
    let a = app.autolaunch();
    if on { a.enable() } else { a.disable() }.map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<PathBuf> {
    app.dialog().file().blocking_pick_folder()?.into_path().ok()
}

#[tauri::command]
fn rename(app: AppHandle, state: Shared, id: u64, name: String) -> Reply<Shot> {
    let r = state.store().rename(id, &name);
    finish(&app, r)
}

#[tauri::command]
fn undo(app: AppHandle, state: Shared, id: u64) -> Reply<Shot> {
    let r = state.store().undo(id);
    finish(&app, r)
}

/// Reads the picture and names it after its text.
#[tauri::command]
async fn name_from_text(app: AppHandle, state: Shared<'_>, id: u64) -> Reply<Shot> {
    let entry = state.store().entry(id).cloned();
    let entry = entry.filter(|e| e.path().is_file()).ok_or("This screenshot was moved or deleted.")?;
    let name = system::read_text(&entry.path()).iter().find_map(|lines| naming::from_text(entry.source.as_deref(), lines));
    let r = state.store().switch_to(id, name);
    finish(&app, r)
}

fn finish(app: &AppHandle, r: std::io::Result<Entry>) -> Reply<Shot> {
    let shot = r.map(Shot::from).map_err(|e| e.to_string())?;
    let _ = app.emit("changed", ());
    Ok(shot)
}

#[tauri::command]
fn clear_history(app: AppHandle, state: Shared) -> Reply<()> {
    state.store().clear_history().map_err(|e| e.to_string())?;
    let _ = app.emit("changed", ());
    Ok(())
}

#[tauri::command]
async fn reveal(state: Shared<'_>, id: u64) -> Reply<()> {
    let path = state.store().entry(id).map(Entry::path);
    match path {
        Some(p) if p.is_file() => {
            system::reveal(&p);
            Ok(())
        }
        _ => Err("This screenshot was moved or deleted.".into()),
    }
}

/// The card has drawn itself and knows how tall it is.
#[tauri::command]
fn card_ready(app: AppHandle, state: Shared, height: f64) -> tauri::Result<()> {
    let Some(card) = app.get_webview_window("card") else { return Ok(()) };
    let corner = state.store().settings.corner;
    card.set_size(LogicalSize::new(CARD_WIDTH, height))?;
    let at = card.cursor_position().unwrap_or_default();
    let monitor = match card.monitor_from_point(at.x, at.y)? {
        Some(m) => m,
        None => match card.primary_monitor()? {
            Some(m) => m,
            None => return Ok(()),
        },
    };
    let (area, scale) = (*monitor.work_area(), monitor.scale_factor());
    let (w, h) = ((CARD_WIDTH * scale) as i32, (height * scale) as i32);
    let x = match corner {
        Corner::Left => area.position.x,
        Corner::Right => area.position.x + area.size.width as i32 - w,
    };
    card.set_position(PhysicalPosition::new(x, area.position.y + area.size.height as i32 - h))?;
    system::show_quietly(&card);
    Ok(())
}

#[tauri::command]
fn card_hide(app: AppHandle) {
    if let Some(card) = app.get_webview_window("card") {
        let _ = card.set_focusable(false);
        system::hide(&card);
    }
}

/// The card only takes the keyboard while a name is being typed.
#[tauri::command]
fn card_typing(app: AppHandle, on: bool) -> tauri::Result<()> {
    if let Some(card) = app.get_webview_window("card") {
        card.set_focusable(on)?;
        if on {
            card.set_focus()?;
        }
    }
    Ok(())
}

fn start_watching(app: &AppHandle) {
    let state = app.state::<App>();
    let mut folders = state.store().settings.folders.clone();
    if let Some(f) = system::screenshots_folder() {
        let _ = std::fs::create_dir_all(&f);
        if !folders.contains(&f) {
            folders.push(f);
        }
    }
    for f in &folders {
        let _ = app.asset_protocol_scope().allow_directory(f, false);
    }
    *state.watcher.lock().unwrap() = watch::folders(&folders, state.found.clone()).ok();
}

/// Picks a name for what was captured. Also tells whether the picture had to be read.
fn name_scene(scene: &watch::Scene, path: &Path, stamp: &str) -> (Option<naming::Suggestion>, bool) {
    let window = scene.window.as_ref();
    let on_desktop = window.is_some_and(|w| w.exe == "explorer.exe" && w.title.is_empty());
    if let (true, Some(area)) = (on_desktop, scene.area) {
        if let Some(pick) = naming::name_things(&system::desktop_things(area)) {
            return (Some(pick), false);
        }
    }
    if naming::title_is_enough(window) && (!scene.detail || window.is_some_and(naming::is_private)) {
        // A private window counts as read, so its text is never offered as a name.
        return (naming::suggest(window, &[], stamp, false), window.is_some_and(naming::is_private));
    }
    // English first, then the person's own language if that gave nothing.
    let texts = system::read_text(path);
    let source_only = naming::suggest(window, &[], stamp, false);
    let pick = texts
        .iter()
        .map(|lines| naming::suggest(window, lines, stamp, scene.detail))
        .find(|p| *p != source_only)
        .unwrap_or(source_only);
    (pick, true)
}

/// Names screenshots one at a time, in the order they arrive.
fn name_screenshots(app: AppHandle, found: Receiver<PathBuf>, front: watch::Front) {
    for path in found {
        let state = app.state::<App>();
        let wanted = {
            let store = state.store();
            store.settings.enabled && !store.is_ours(&path)
        };
        if !wanted || !watch::is_screenshot(&path) {
            continue;
        }
        let scene = front.take();
        if !watch::wait_until_written(&path) {
            continue;
        }
        let now = chrono::Local::now();
        let stamp = now.format("%Y-%m-%d %H.%M").to_string();
        let (mut pick, read) = name_scene(&scene, &path, &stamp);
        let mut store = state.store();
        let add_date = store.settings.add_date;
        let date = now.format("%Y-%m-%d").to_string();
        let dated = |n: String| if add_date && !n.contains(&date) { format!("{n} ({date})") } else { n };
        if let Some(p) = &mut pick {
            p.name = dated(std::mem::take(&mut p.name));
            p.other = p.other.take().map(dated);
        }
        let added = store.add(&path, pick, !read, now.timestamp_millis());
        drop(store);
        if let Ok(entry) = added {
            let _ = app.emit_to("card", "shot", Shot::from(entry));
            let _ = app.emit("changed", ());
        }
    }
}

fn open_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("main.html".into()))
        .title("Tapeshot")
        .inner_size(760.0, 620.0)
        .min_inner_size(560.0, 460.0)
        .center()
        .build();
}

fn make_card(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, "card", WebviewUrl::App("card.html".into()))
        .title("Tapeshot card")
        .inner_size(CARD_WIDTH, 300.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        // The card never shows up in the next screenshot.
        .content_protected(true)
        .build()
}

struct TrayToggle(CheckMenuItem<tauri::Wry>);

fn sync_tray(app: &AppHandle) {
    let on = app.state::<App>().store().settings.enabled;
    if let Some(t) = app.try_state::<TrayToggle>() {
        let _ = t.0.set_checked(on);
    }
}

fn make_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Tapeshot", true, None::<&str>)?;
    let on = app.state::<App>().store().settings.enabled;
    let toggle = CheckMenuItem::with_id(app, "toggle", "Name new screenshots", true, on, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &toggle, &PredefinedMenuItem::separator(app)?, &quit])?;
    app.manage(TrayToggle(toggle));
    let mut tray = TrayIconBuilder::with_id("tray").tooltip("Tapeshot").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, e| match e.id().as_ref() {
        "open" => open_main(app),
        "toggle" => {
            let state = app.state::<App>();
            let mut s = state.store().settings.clone();
            s.enabled = !s.enabled;
            let _ = save_settings(app.clone(), state, s);
        }
        "quit" => app.exit(0),
        _ => {}
    })
    .on_tray_icon_event(|tray, e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            open_main(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| open_main(app)))
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--quiet"])))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_drag::init())
        .invoke_handler(tauri::generate_handler![
            overview, save_settings, start_with_windows, pick_folder, rename, undo, name_from_text, clear_history, reveal, card_ready, card_hide,
            card_typing
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let (tx, rx) = channel();
            let store = Store::open(app.path().app_data_dir()?);
            app.manage(App { store: Mutex::new(store), watcher: Mutex::new(None), found: tx });
            make_card(&handle)?;
            make_tray(&handle)?;
            start_watching(&handle);
            let front = watch::Front::start();
            let worker = handle.clone();
            thread::spawn(move || name_screenshots(worker, rx, front));
            if !std::env::args().any(|a| a == "--quiet") {
                open_main(&handle);
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            // Alt+F4 on the card hides it instead of removing it.
            if let (WindowEvent::CloseRequested { api, .. }, "card") = (e, w.label()) {
                api.prevent_close();
                card_hide(w.app_handle().clone());
            }
        })
        .build(tauri::generate_context!())
        .expect("Tapeshot could not start")
        .run(|_, e| {
            // Closing the window leaves Tapeshot in the tray.
            if let RunEvent::ExitRequested { api, code: None, .. } = e {
                api.prevent_exit();
            }
        });
}
