//! Everything that talks to Windows directly.

use crate::{
    naming::{Kind, Line, Thing, Window},
    watch::{main_window, Area, Scene},
};
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows::{
    core::{w, Interface, HSTRING, PCWSTR, PWSTR},
    Globalization::Language,
    Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::{FileAccessMode, StorageFile},
    Win32::{
        Foundation::{CloseHandle, HWND, POINT, RECT},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER},
            Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
            WinRT::{RoInitialize, RO_INIT_MULTITHREADED},
        },
        UI::{
            Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Children, UIA_ListItemControlTypeId},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            Shell::{FOLDERID_Desktop, FOLDERID_PublicDesktop, FOLDERID_Screenshots, ILCreateFromPathW, ILFree, SHGetKnownFolderPath, SHOpenFolderAndSelectItems, KF_FLAG_DEFAULT},
            WindowsAndMessaging::{
                FindWindowExW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetTopWindow, GetWindow,
                GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetWindowPos,
                ShowWindow, GWL_EXSTYLE, GW_HWNDNEXT, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SM_SWAPBUTTON, WS_EX_TRANSPARENT,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
            },
        },
    },
};

pub fn screenshots_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Screenshots)
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

const CAPTURE_TOOLS: &[&str] =
    &["snippingtool.exe", "screenclippinghost.exe", "screensketch.exe", "sharex.exe", "lightshot.exe", "greenshot.exe"];
/// Parts of Windows that come and go over the window people mean.
const OVERLAYS: &[&str] = &[
    "tapeshot.exe", "shellexperiencehost.exe", "startmenuexperiencehost.exe", "searchhost.exe", "searchapp.exe",
    "textinputhost.exe", "lockapp.exe", "shellhost.exe",
];
const SHELL_CLASSES: &[&str] = &[
    "XamlExplorerHostIslandWindow", "ForegroundStaging", "TaskListThumbnailWnd", "MultitaskingViewFrame",
    "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland",
];

fn is_taskbar(class: &str) -> bool {
    matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

fn is_desktop(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW")
}

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn title_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// `None` for capture tools and passing parts of Windows.
fn describe(hwnd: HWND, class: &str) -> Option<Window> {
    if SHELL_CLASSES.contains(&class) {
        return None;
    }
    if is_taskbar(class) {
        return Some(Window { exe: String::new(), title: "Taskbar".into() });
    }
    if is_desktop(class) {
        return Some(Window { exe: "explorer.exe".into(), title: String::new() });
    }
    let exe = unsafe { program_of(hwnd) }.unwrap_or_default();
    let lower = exe.to_lowercase();
    if CAPTURE_TOOLS.contains(&lower.as_str()) || OVERLAYS.contains(&lower.as_str()) {
        return None;
    }
    let title = title_of(hwnd);
    (!exe.is_empty() || !title.is_empty()).then_some(Window { exe, title })
}

/// The window in front, unless it is a capture tool or part of the taskbar.
pub fn front_window() -> Option<Window> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let class = class_of(hwnd);
    if is_taskbar(&class) {
        return None;
    }
    describe(hwnd, &class)
}

/// A capture tool has laid itself over the whole screen, waiting for a selection.
pub fn is_capturing() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut r = RECT::default();
        !hwnd.is_invalid()
            && GetWindowRect(hwnd, &mut r).is_ok()
            && r.right - r.left >= GetSystemMetrics(SM_CXSCREEN) - 2
            && r.bottom - r.top >= GetSystemMetrics(SM_CYSCREEN) - 2
            && program_of(hwnd).is_some_and(|e| CAPTURE_TOOLS.contains(&e.to_lowercase().as_str()))
    }
}

/// Where the mouse is, and whether its main button is held.
pub fn mouse() -> ((i32, i32), bool) {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let main = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        ((p.x, p.y), GetAsyncKeyState(main.0 as i32) < 0)
    }
}

/// Looks beneath the capture tool for the window that was selected.
pub fn scene_under(area: Area) -> Scene {
    let mut found: Vec<(Window, Area)> = Vec::new();
    unsafe {
        let mut next = GetTopWindow(None).ok();
        while let Some(hwnd) = next {
            next = GetWindow(hwnd, GW_HWNDNEXT).ok();
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                continue;
            }
            // Click-through decorations, such as custom cursors, are not what people capture.
            if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 {
                continue;
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            let class = class_of(hwnd);
            let special = is_taskbar(&class) || is_desktop(&class);
            if cloaked != 0 || (!special && title_of(hwnd).is_empty()) {
                continue;
            }
            let mut r = RECT::default();
            let size = std::mem::size_of::<RECT>() as u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size).is_err() {
                let _ = GetWindowRect(hwnd, &mut r);
            }
            if let Some(w) = describe(hwnd, &class) {
                found.push((w, Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }));
            }
        }
    }
    let areas: Vec<Area> = found.iter().map(|(_, a)| *a).collect();
    match main_window(&area, &areas) {
        Some(i) => {
            let (window, whole) = found.swap_remove(i);
            Scene { window: Some(window), area: Some(area), detail: area.size() * 5 < whole.size() }
        }
        None => Scene { area: Some(area), ..Scene::default() },
    }
}

/// Desktop icons inside the area, by the names Windows gives them.
pub fn desktop_things(area: Area) -> Vec<Thing> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        icons_in(area).unwrap_or_default()
    }
}

unsafe fn icons_in(area: Area) -> Option<Vec<Thing>> {
    let list = icon_list()?;
    let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
    let icons = ui.ElementFromHandle(list).ok()?.FindAll(TreeScope_Children, &ui.CreateTrueCondition().ok()?).ok()?;
    let folders: Vec<PathBuf> = [FOLDERID_Desktop, FOLDERID_PublicDesktop].iter().filter_map(known_folder).collect();
    let mut things = Vec::new();
    for i in 0..icons.Length().ok()? {
        let Ok(icon) = icons.GetElement(i) else { continue };
        if icon.CurrentControlType().ok() != Some(UIA_ListItemControlTypeId) {
            continue;
        }
        let (Ok(r), Ok(name)) = (icon.CurrentBoundingRectangle(), icon.CurrentName()) else { continue };
        if area.holds((r.left + r.right) / 2, (r.top + r.bottom) / 2) {
            let name = name.to_string();
            let kind = kind_of(&name, &folders);
            things.push(Thing { name, kind });
        }
    }
    Some(things)
}

/// The list that holds the desktop icons. Which window owns it depends on the wallpaper.
unsafe fn icon_list() -> Option<HWND> {
    for owner in [w!("Progman"), w!("WorkerW")] {
        let mut window = FindWindowExW(None, None, owner, None).ok();
        while let Some(h) = window {
            if let Ok(view) = FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None) {
                return FindWindowExW(Some(view), None, w!("SysListView32"), None).ok();
            }
            window = FindWindowExW(None, Some(h), owner, None).ok();
        }
    }
    None
}

fn kind_of(name: &str, folders: &[PathBuf]) -> Kind {
    for f in folders {
        if f.join(name).is_dir() {
            return Kind::Folder;
        }
        if ["lnk", "url", "exe"].iter().any(|e| f.join(format!("{name}.{e}")).is_file()) {
            return Kind::App;
        }
    }
    Kind::Other
}

unsafe fn program_of(hwnd: HWND) -> Option<String> {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
    let _ = CloseHandle(process);
    ok.ok()?;
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    path.rsplit('\\').next().map(String::from)
}

/// Reads the text in a picture with the recognition built into Windows. English comes
/// first; the person's own language follows, for pictures with no English in them.
pub fn read_text(path: &Path) -> Vec<Vec<Line>> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let english = OcrEngine::AvailableRecognizerLanguages().ok().and_then(|langs| {
        langs.into_iter().find(|l| l.LanguageTag().is_ok_and(|t| t.to_string().starts_with("en")))
    });
    let engines = [
        english.and_then(|l: Language| OcrEngine::TryCreateFromLanguage(&l).ok()),
        OcrEngine::TryCreateFromUserProfileLanguages().ok(),
    ];
    let Ok((bitmap, scale)) = load(path) else { return Vec::new() };
    engines.into_iter().flatten().filter_map(|e| recognize(&e, &bitmap, scale).ok()).collect()
}

/// Loads a picture, shrunk if it is larger than the recognizer accepts.
fn load(path: &Path) -> windows::core::Result<(SoftwareBitmap, f32)> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.get()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    let max = OcrEngine::MaxImageDimension()?.min(4096);
    let scale = (max as f32 / w.max(h) as f32).min(1.0);
    let transform = BitmapTransform::new()?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    transform.SetScaledWidth(((w as f32 * scale) as u32).max(1))?;
    transform.SetScaledHeight(((h as f32 * scale) as u32).max(1))?;
    let bitmap = decoder
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .get()?;
    let _ = stream.cast::<windows::Foundation::IClosable>().and_then(|s| s.Close());
    Ok((bitmap, scale))
}

fn recognize(engine: &OcrEngine, bitmap: &SoftwareBitmap, scale: f32) -> windows::core::Result<Vec<Line>> {
    let height = bitmap.PixelHeight()?.max(1) as f32;
    let result = engine.RecognizeAsync(bitmap)?.get()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        let (mut top, mut bottom) = (f32::MAX, 0f32);
        for word in line.Words()? {
            let r = word.BoundingRect()?;
            top = top.min(r.Y);
            bottom = bottom.max(r.Y + r.Height);
        }
        if bottom > top {
            lines.push(Line { text: line.Text()?.to_string(), top: top / height, height: (bottom - top) / scale });
        }
    }
    Ok(lines)
}

/// Opens the folder with the file selected.
pub fn reveal(path: &Path) {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        let item = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
    }
}

/// Shows the card without taking the keyboard away from what the person is doing.
pub fn show_quietly(w: &tauri::WebviewWindow) {
    if let Ok(h) = w.hwnd() {
        let hwnd = HWND(h.0 as _);
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

pub fn hide(w: &tauri::WebviewWindow) {
    if let Ok(h) = w.hwnd() {
        unsafe {
            let _ = ShowWindow(HWND(h.0 as _), SW_HIDE);
        }
    }
}

#[cfg(test)]
mod tests {
    /// Run on a real Windows PC: `cargo test reads_a_picture -- --ignored`
    #[test]
    #[ignore = "needs the text recognition that ships with Windows"]
    fn reads_a_picture() {
        let p = std::path::absolute("tests/sample.png").unwrap();
        let all = super::read_text(&p);
        assert!(all.iter().flatten().any(|l| l.text.contains("Harbour Street")), "{all:?}");
    }
}
