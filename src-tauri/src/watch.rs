//! Notices new screenshots and remembers which window was in front.

use crate::{naming, naming::Window, system};
use notify::{
    event::{CreateKind, ModifyKind, RenameMode},
    Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{mpsc::Sender, Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// A rectangle on the screen, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Self {
        Self { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) }
    }
    pub fn holds(&self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn size(&self) -> i64 {
        (self.right - self.left).max(0) as i64 * (self.bottom - self.top).max(0) as i64
    }
    /// Points spread evenly over the area.
    fn points(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        let at = |from: i32, to: i32, i: i32| from + (to - from) * (2 * i + 1) / 14;
        (0..49).map(move |i| (at(self.left, self.right, i % 7), at(self.top, self.bottom, i / 7)))
    }
}

/// Which window fills most of the area. `windows` runs from front to back.
pub fn main_window(area: &Area, windows: &[Area]) -> Option<usize> {
    let mut votes = vec![0; windows.len()];
    for (x, y) in area.points() {
        if let Some(i) = windows.iter().position(|w| w.holds(x, y)) {
            votes[i] += 1;
        }
    }
    let (i, n) = votes.iter().enumerate().max_by_key(|(i, n)| (**n, usize::MAX - i))?;
    (*n > 0).then_some(i)
}

/// What a screenshot was taken of.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub window: Option<Window>,
    /// The part that was selected, when it was dragged out with the mouse.
    pub area: Option<Area>,
    /// The selection is a small part of the window.
    pub detail: bool,
}

#[derive(Default)]
struct Seen {
    front: Option<Window>,
    picked: Option<(Scene, Instant)>,
}

/// Follows what the person is looking at. Capture tools cover it before the file
/// arrives, so it has to be noted beforehand.
#[derive(Clone, Default)]
pub struct Front(Arc<Mutex<Seen>>);

impl Front {
    pub fn start() -> Self {
        let front = Self::default();
        let seen = front.0.clone();
        thread::spawn(move || {
            let mut capturing = false;
            let mut pressed: Option<(i32, i32)> = None;
            loop {
                if !system::is_capturing() {
                    capturing = false;
                    pressed = None;
                    if let Some(w) = system::front_window() {
                        seen.lock().unwrap().front = Some(w);
                    }
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                if !capturing {
                    capturing = true;
                    seen.lock().unwrap().picked = None;
                }
                let (at, down) = system::mouse();
                match (pressed, down) {
                    (None, true) => pressed = Some(at),
                    (Some(from), false) => {
                        pressed = None;
                        let area = Area::between(from, at);
                        // The first drag selects; later ones draw on the picture.
                        let mut seen = seen.lock().unwrap();
                        if area.right - area.left > 8 && area.bottom - area.top > 8 && seen.picked.is_none() {
                            seen.picked = Some((system::scene_under(area), Instant::now()));
                        }
                    }
                    _ => {}
                }
                if let Some((_, last)) = seen.lock().unwrap().picked.as_mut() {
                    *last = Instant::now();
                }
                thread::sleep(Duration::from_millis(12));
            }
        });
        front
    }

    /// The selection just made, or else the window in front.
    pub fn take(&self) -> Scene {
        let mut seen = self.0.lock().unwrap();
        match seen.picked.take() {
            Some((scene, last)) if last.elapsed() < Duration::from_secs(6) => scene,
            _ => Scene { window: seen.front.clone(), ..Scene::default() },
        }
    }
}

/// Watches the folders and sends each path that may be a new screenshot.
pub fn folders(folders: &[PathBuf], tx: Sender<PathBuf>) -> notify::Result<RecommendedWatcher> {
    let mut w = notify::recommended_watcher(move |event: notify::Result<Event>| {
        let Ok(event) = event else { return };
        let path = match event.kind {
            EventKind::Create(CreateKind::File | CreateKind::Any) => event.paths.first(),
            // Some tools write a temporary file first and then rename it.
            EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Both)) => event.paths.last(),
            _ => None,
        };
        if let Some(p) = path {
            let _ = tx.send(p.clone());
        }
    })?;
    for f in folders {
        let _ = w.watch(f, RecursiveMode::NonRecursive);
    }
    Ok(w)
}

pub fn is_screenshot(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") && naming::has_default_name(&stem) && is_fresh(path)
}

/// A screenshot is seconds old. Old ones that a sync client brings in are left alone.
fn is_fresh(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(60))
        .unwrap_or(false)
}

/// Waits until the capture tool has finished writing.
pub fn wait_until_written(path: &Path) -> bool {
    let start = Instant::now();
    let mut last = 0;
    while start.elapsed() < Duration::from_secs(6) {
        let size = fs::File::open(path).and_then(|f| f.metadata()).map(|m| m.len()).unwrap_or(0);
        if size > 0 && size == last {
            return true;
        }
        last = size;
        thread::sleep(Duration::from_millis(90));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn finds_the_window_that_was_captured() {
        let a = |l, t, r, b| Area { left: l, top: t, right: r, bottom: b };
        let (small, big, desktop) = (a(100, 100, 500, 400), a(0, 0, 1200, 800), a(0, 0, 1920, 1080));
        let windows = [small, big, desktop];
        assert_eq!(main_window(&a(120, 120, 300, 300), &windows), Some(0));
        assert_eq!(main_window(&a(450, 300, 1100, 790), &windows), Some(1));
        assert_eq!(main_window(&a(1300, 100, 1500, 300), &windows), Some(2));
        assert_eq!(main_window(&a(-500, 0, -100, 300), &windows), None);
        assert_eq!(main_window(&a(-1900, 10, -1000, 300), &[a(-1920, 0, 0, 1080)]), Some(0), "screen on the left");
        assert_eq!(Area::between((50, 9), (10, 40)), a(10, 9, 50, 40));
    }

    #[test]
    fn sees_new_and_renamed_files() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().canonicalize().unwrap();
        let (tx, rx) = channel();
        let _w = folders(&[dir.clone()], tx).unwrap();
        thread::sleep(Duration::from_millis(200));
        fs::write(dir.join("Screenshot 1.png"), "x").unwrap();
        fs::write(dir.join("a.tmp"), "x").unwrap();
        fs::rename(dir.join("a.tmp"), dir.join("Screenshot 2.png")).unwrap();
        let mut seen = Vec::new();
        while let Ok(p) = rx.recv_timeout(Duration::from_millis(800)) {
            if is_screenshot(&p) && wait_until_written(&p) {
                seen.push(p.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
        seen.dedup();
        assert_eq!(seen, ["Screenshot 1.png", "Screenshot 2.png"]);
    }

    #[test]
    fn leaves_other_files_alone() {
        let t = tempfile::tempdir().unwrap();
        for n in ["holiday.png", "Screenshot 1.txt"] {
            fs::write(t.path().join(n), "x").unwrap();
            assert!(!is_screenshot(&t.path().join(n)), "{n}");
        }
        let old = t.path().join("Screenshot old.png");
        fs::write(&old, "x").unwrap();
        fs::File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
        assert!(!is_screenshot(&old));
    }
}
