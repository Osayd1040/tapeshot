//! Settings, history and the renames themselves.

use crate::naming::{self, Suggestion};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

const HISTORY_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corner {
    /// Windows shows its own notifications on the right.
    #[default]
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tape {
    #[default]
    Maroon,
    Black,
    Green,
    Mustard,
    White,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub corner: Corner,
    pub tape: Tape,
    pub seconds: u32,
    pub add_date: bool,
    /// Folders to watch besides the Windows Screenshots folder.
    pub folders: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            corner: Corner::Left,
            tape: Tape::Maroon,
            seconds: 7,
            add_date: false,
            folders: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: u64,
    pub folder: PathBuf,
    /// File name the screenshot arrived with.
    pub original: String,
    /// File name it has now.
    pub current: String,
    pub other: Option<String>,
    /// Where it was taken, such as "YouTube".
    #[serde(default)]
    pub source: Option<String>,
    /// The picture's text has not been read, so it may still give another name.
    #[serde(default)]
    pub unread: bool,
    /// Milliseconds since 1970.
    pub at: i64,
}

impl Entry {
    pub fn path(&self) -> PathBuf {
        self.folder.join(&self.current)
    }
}

pub struct Store {
    dir: PathBuf,
    pub settings: Settings,
    pub history: VecDeque<Entry>,
    /// Paths this program just wrote, so the watcher does not name them again.
    ours: HashSet<PathBuf>,
}

impl Store {
    pub fn open(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        Self {
            settings: read_json(&dir.join("settings.json")).unwrap_or_default(),
            history: read_json(&dir.join("history.json")).unwrap_or_default(),
            ours: HashSet::new(),
            dir,
        }
    }

    pub fn save_settings(&mut self, settings: Settings) -> io::Result<()> {
        write_json(&self.dir.join("settings.json"), &settings)?;
        self.settings = settings;
        Ok(())
    }

    fn save_history(&self) -> io::Result<()> {
        write_json(&self.dir.join("history.json"), &self.history)
    }

    pub fn clear_history(&mut self) -> io::Result<()> {
        self.history.clear();
        self.save_history()
    }

    pub fn is_ours(&self, path: &Path) -> bool {
        self.ours.contains(path)
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.history.iter().find(|e| e.id == id)
    }

    /// Records a new screenshot and gives it `name`. With no name the file keeps its own.
    pub fn add(&mut self, path: &Path, pick: Option<Suggestion>, unread: bool, at: i64) -> io::Result<Entry> {
        let (folder, original) = parts(path)?;
        let current = match &pick {
            Some(p) => self.move_file(&folder, &original, &p.name)?,
            None => original.clone(),
        };
        let id = self.history.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let Suggestion { other, source, .. } = pick.unwrap_or_default();
        let entry = Entry { id, folder, original, current, other, source, unread, at };
        self.history.push_front(entry.clone());
        self.history.truncate(HISTORY_LIMIT);
        self.save_history()?;
        Ok(entry)
    }

    /// Renames to text the person typed or picked.
    pub fn rename(&mut self, id: u64, text: &str) -> io::Result<Entry> {
        let name = naming::clean_file_name(text)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Type at least one letter or number."))?;
        let e = self.entry(id).cloned().ok_or_else(gone)?;
        let before = stem(&e.current);
        if before == name {
            return Ok(e);
        }
        let current = self.move_file(&e.folder, &e.current, &name)?;
        self.update(id, |x| {
            // The name being replaced becomes the second choice, so switching works both ways.
            if x.other.as_deref() == Some(name.as_str()) {
                x.other = Some(before.clone());
            }
            x.current = current;
        })
    }

    /// Switches to a name found later, keeping the present one as the second choice.
    pub fn switch_to(&mut self, id: u64, name: Option<String>) -> io::Result<Entry> {
        let found = name.clone();
        let e = self.update(id, |x| {
            x.unread = false;
            x.other = found;
        })?;
        match name {
            Some(n) if n != stem(&e.current) => self.rename(id, &n),
            _ => {
                self.update(id, |x| x.other = None)?;
                Err(io::Error::new(io::ErrorKind::NotFound, "There is no clear text in this picture."))
            }
        }
    }

    /// Gives the screenshot back the name it arrived with.
    pub fn undo(&mut self, id: u64) -> io::Result<Entry> {
        let e = self.entry(id).cloned().ok_or_else(gone)?;
        if e.current == e.original {
            return Ok(e);
        }
        let named = stem(&e.current);
        let current = self.move_file(&e.folder, &e.current, &stem(&e.original))?;
        self.update(id, |x| {
            x.current = current;
            x.other = Some(named);
        })
    }

    fn update(&mut self, id: u64, change: impl FnOnce(&mut Entry)) -> io::Result<Entry> {
        let e = self.history.iter_mut().find(|e| e.id == id).ok_or_else(gone)?;
        change(e);
        let e = e.clone();
        self.save_history()?;
        Ok(e)
    }

    /// Never overwrites: a taken name gets " (2)", " (3)" and so on.
    fn move_file(&mut self, folder: &Path, from: &str, stem: &str) -> io::Result<String> {
        let source = folder.join(from);
        if !source.is_file() {
            return Err(gone());
        }
        let ext = Path::new(from).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let mut n = 1;
        let name = loop {
            let name = if n == 1 { format!("{stem}{ext}") } else { format!("{stem} ({n}){ext}") };
            // Changing only capitals points at the same file on Windows.
            if name.to_lowercase() == from.to_lowercase() || !folder.join(&name).exists() {
                break name;
            }
            n += 1;
        };
        let target = folder.join(&name);
        self.ours.insert(target.clone());
        // The screenshot tool or a sync client may hold the file for a moment.
        let mut tries = 0;
        while let Err(e) = fs::rename(&source, &target) {
            tries += 1;
            if tries == 12 || e.kind() == io::ErrorKind::NotFound {
                self.ours.remove(&target);
                return Err(e);
            }
            sleep(Duration::from_millis(120));
        }
        Ok(name)
    }
}

fn gone() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "This screenshot was moved or deleted.")
}

pub fn stem(file: &str) -> String {
    Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn parts(path: &Path) -> io::Result<(PathBuf, String)> {
    match (path.parent(), path.file_name()) {
        (Some(d), Some(f)) => Ok((d.to_path_buf(), f.to_string_lossy().into_owned())),
        _ => Err(gone()),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, other: Option<&str>) -> Option<Suggestion> {
        Some(Suggestion { name: name.into(), other: other.map(Into::into), source: None })
    }

    fn setup() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = Store::open(t.path().join("data"));
        (t, s)
    }
    fn shot(t: &tempfile::TempDir, name: &str) -> PathBuf {
        let p = t.path().join(name);
        fs::write(&p, name).unwrap();
        p
    }

    #[test]
    fn names_undoes_and_switches() {
        let (t, mut s) = setup();
        let p = shot(&t, "Screenshot 1.png");
        let e = s.add(&p, named("YouTube - Rust", Some("YouTube - Chapter two")), false, 5).unwrap();
        assert_eq!(e.current, "YouTube - Rust.png");
        assert!(!p.exists() && s.is_ours(&e.path()));

        let e = s.rename(e.id, "YouTube - Chapter two").unwrap();
        assert_eq!((e.current.as_str(), e.other.as_deref()), ("YouTube - Chapter two.png", Some("YouTube - Rust")));

        let e = s.undo(e.id).unwrap();
        assert_eq!(e.current, "Screenshot 1.png");
        assert_eq!(fs::read_to_string(&p).unwrap(), "Screenshot 1.png");
        assert!(s.is_ours(&p), "the restored file must not be named again");
        assert_eq!(e.other.as_deref(), Some("YouTube - Chapter two"));
    }

    #[test]
    fn a_name_can_be_found_later() {
        let (t, mut s) = setup();
        let e = s.add(&shot(&t, "Screenshot 1.png"), named("YouTube - Rust", None), true, 1).unwrap();
        let e = s.switch_to(e.id, Some("YouTube - Subscribe".into())).unwrap();
        assert_eq!((e.current.as_str(), e.other.as_deref(), e.unread), ("YouTube - Subscribe.png", Some("YouTube - Rust"), false));
        let e = s.add(&shot(&t, "Screenshot 2.png"), named("Two", None), true, 1).unwrap();
        assert!(s.switch_to(e.id, None).is_err());
        assert_eq!((s.entry(e.id).unwrap().current.as_str(), s.entry(e.id).unwrap().unread), ("Two.png", false));
    }

    #[test]
    fn never_overwrites() {
        let (t, mut s) = setup();
        shot(&t, "Notes.png");
        let a = s.add(&shot(&t, "Screenshot 1.png"), named("Notes", None), false, 1).unwrap();
        let b = s.add(&shot(&t, "Screenshot 2.png"), named("Notes", None), false, 2).unwrap();
        assert_eq!((a.current.as_str(), b.current.as_str()), ("Notes (2).png", "Notes (3).png"));
        assert_eq!(fs::read_to_string(t.path().join("Notes.png")).unwrap(), "Notes.png");
        assert_ne!(a.id, b.id);
    }

    #[test]
    fn typed_names_are_checked() {
        let (t, mut s) = setup();
        let e = s.add(&shot(&t, "Screenshot 1.png"), None, false, 1).unwrap();
        assert_eq!(e.current, "Screenshot 1.png");
        assert!(s.rename(e.id, " ?? ").is_err());
        assert_eq!(s.rename(e.id, "../up").unwrap().current, "..-up.png");
        fs::remove_file(t.path().join("..-up.png")).unwrap();
        assert!(s.undo(e.id).unwrap_err().to_string().contains("moved or deleted"));
    }

    #[test]
    fn survives_a_restart() {
        let (t, mut s) = setup();
        s.add(&shot(&t, "Screenshot 1.png"), named("One", None), false, 1).unwrap();
        s.save_settings(Settings { tape: Tape::Green, ..Default::default() }).unwrap();
        let s = Store::open(t.path().join("data"));
        assert_eq!((s.history.len(), s.settings.tape), (1, Tape::Green));
        fs::write(t.path().join("data/settings.json"), "{ broken").unwrap();
        assert_eq!(Store::open(t.path().join("data")).settings, Settings::default());
    }
}
