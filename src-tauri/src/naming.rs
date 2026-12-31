//! Turns "what was on screen" into a file name. Pure functions, no system calls.

/// The window that was in front when the screenshot was taken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    /// Program file, such as `chrome.exe`.
    pub exe: String,
    pub title: String,
}

/// One line of text found in the picture.
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    /// Distance from the top of the picture, from 0 to 1.
    pub top: f32,
    /// Text height in pixels.
    pub height: f32,
}

/// Something on the desktop that was inside the captured area.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    App,
    Folder,
    Other,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    pub name: String,
    /// A second choice, when both the window and the picture gave a good name.
    pub other: Option<String>,
    /// Where it was taken, such as "YouTube".
    pub source: Option<String>,
}

impl Suggestion {
    fn only(name: String) -> Self {
        Self { name, ..Self::default() }
    }
}

/// Names a capture of desktop icons after the icons: "Box app", "Box and Canva".
pub fn name_things(things: &[Thing]) -> Option<Suggestion> {
    let names: Vec<String> = things.iter().map(|t| strip_extension(&tidy(&t.name))).filter(|n| !n.is_empty()).collect();
    let text = match (names.as_slice(), things) {
        ([], _) => return None,
        ([name], [thing]) => match thing.kind {
            Kind::App if !name.to_lowercase().ends_with("app") => format!("{name} app"),
            Kind::Folder => format!("{name} folder"),
            _ => name.clone(),
        },
        ([a], _) => a.clone(),
        ([a, b], _) => format!("{a} and {b}"),
        ([a, b, c], _) => format!("{a}, {b} and {c}"),
        _ => "Desktop icons".into(),
    };
    clean_file_name(&text).map(Suggestion::only)
}

const MAX_CHARS: usize = 64;

const BROWSERS: &[&str] = &[
    "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "chromium", "zen", "librewolf",
];

const BROWSER_SUFFIXES: &[&str] = &[
    "Google Chrome",
    "Microsoft Edge",
    "Mozilla Firefox",
    "Brave",
    "Opera",
    "Vivaldi",
    "Chromium",
    "Arc",
    "Zen Browser",
    "LibreWolf",
];

/// Program file and the name people know it by.
const APPS: &[(&str, &str)] = &[
    ("code", "VS Code"),
    ("cursor", "Cursor"),
    ("devenv", "Visual Studio"),
    ("winword", "Word"),
    ("excel", "Excel"),
    ("powerpnt", "PowerPoint"),
    ("outlook", "Outlook"),
    ("olk", "Outlook"),
    ("onenote", "OneNote"),
    ("ms-teams", "Teams"),
    ("teams", "Teams"),
    ("whatsapp", "WhatsApp"),
    ("whatsapp.root", "WhatsApp"),
    ("telegram", "Telegram"),
    ("discord", "Discord"),
    ("slack", "Slack"),
    ("spotify", "Spotify"),
    ("figma", "Figma"),
    ("notion", "Notion"),
    ("explorer", "Files"),
    ("windowsterminal", "Terminal"),
    ("powershell", "PowerShell"),
    ("cmd", "Command Prompt"),
    ("notepad", "Notepad"),
    ("notepad++", "Notepad++"),
    ("acrobat", "Acrobat"),
    ("acrord32", "Acrobat"),
    ("mspaint", "Paint"),
    ("photoshop", "Photoshop"),
    ("illustrator", "Illustrator"),
    ("vlc", "VLC"),
    ("zoom", "Zoom"),
    ("claude", "Claude"),
    ("chatgpt", "ChatGPT"),
    ("taskmgr", "Task Manager"),
    ("steam", "Steam"),
    ("steamwebhelper", "Steam"),
    ("obsidian", "Obsidian"),
];

/// Host programs whose own name says nothing about the window.
const HOSTS: &[&str] = &["applicationframehost", "javaw", "java", "python", "pythonw", "electron", "msedgewebview2"];

const SEPARATORS: &[&str] = &[" - ", " – ", " — ", " | ", " · ", " • ", " :: ", " » "];

const NOISE: &[&str] = &[
    "personal", "work", "profile 1", "profile 2", "profile 3", "شخصي", "العمل", "saved", "saved to this pc",
    "autosaved", "autorecovered", "compatibility mode", "read-only", "protected view", "محفوظ", "وضع التوافق",
    "للقراءة فقط", "administrator",
];

const EMPTY_TITLES: &[&str] = &[
    "new tab", "untitled", "home", "start page", "start", "loading", "loading...", "document1",
    "book1", "presentation1", "about:blank", "علامة تبويب جديدة", "صفحة رئيسية", "الرئيسية", "بدون عنوان",
    "مستند1", "file explorer", "مستكشف الملفات", "welcome", "get started",
];

const PLAIN_EXTENSIONS: &[&str] = &[
    "docx", "doc", "xlsx", "xls", "pptx", "ppt", "pdf", "txt", "png", "jpg", "jpeg", "webp", "csv", "md",
];

/// How tools name a screenshot when nobody picks a name.
const DEFAULT_NAMES: &[&str] = &[
    "screenshot", "screen shot", "screen_shot", "لقطة شاشة", "لقطة الشاشة", "snip", "captura de pantalla",
    "captura de tela", "capture d", "schermata", "schermafbeelding", "bildschirmfoto", "снимок экрана",
    "ekran görüntüsü", "スクリーンショット", "屏幕截图", "螢幕擷取", "스크린샷",
];

pub fn has_default_name(stem: &str) -> bool {
    let s = strip_invisible(stem).to_lowercase();
    DEFAULT_NAMES.iter().any(|d| s.starts_with(d))
}

/// True when the window alone gives a good name, so the picture need not be read.
pub fn title_is_enough(window: Option<&Window>) -> bool {
    window.is_some_and(|w| is_private(w) || read_window(w).1.is_some())
}

/// Picks a name, or `None` when there is nothing to go on. `stamp` is a date and
/// time such as `2027-01-01 01.13`, used when only the program is known. For a small
/// cut-out of a window (`detail`), what it shows matters more than the window's title.
pub fn suggest(window: Option<&Window>, lines: &[Line], stamp: &str, detail: bool) -> Option<Suggestion> {
    if window.is_some_and(is_private) {
        return Some(Suggestion::only(format!("Private window {stamp}")));
    }
    let (source, subject) = window.map(read_window).unwrap_or((None, None));
    let program = source.clone().or_else(|| window.and_then(browser_name));
    let headline = headline(lines, source.as_deref());

    let join = |subject: &str| with_source(source.as_deref(), subject);
    let mut first = subject.as_deref().and_then(join);
    let mut second = headline.as_deref().and_then(join);
    if detail && second.is_some() {
        std::mem::swap(&mut first, &mut second);
    }

    let (name, other) = match (first, second) {
        (Some(a), Some(b)) => {
            let other = (a.to_lowercase() != b.to_lowercase()).then_some(b);
            (a, other)
        }
        (Some(name), None) | (None, Some(name)) => (name, None),
        (None, None) => (program.and_then(|s| clean_file_name(&format!("{s} {stamp}")))?, None),
    };
    Some(Suggestion { name, other, source })
}

/// A name from the text in the picture alone.
pub fn from_text(source: Option<&str>, lines: &[Line]) -> Option<String> {
    with_source(source, &headline(lines, source)?)
}

fn with_source(source: Option<&str>, subject: &str) -> Option<String> {
    match source {
        Some(s) => clean_file_name(&format!("{s} - {subject}")),
        None => clean_file_name(subject),
    }
}

/// Private browsing stays private: neither the title nor the text is used.
pub fn is_private(w: &Window) -> bool {
    let t = strip_invisible(&w.title);
    ["InPrivate", "(Incognito)", "Private Browsing", "المتخفي", "التصفح الخاص", "التصفّح المتخفي"]
        .iter()
        .any(|p| t.contains(p))
}

/// "Chrome", for a browser window that says nothing else.
fn browser_name(w: &Window) -> Option<String> {
    let stem = w.exe.to_lowercase();
    let stem = stem.strip_suffix(".exe").unwrap_or(&stem);
    BROWSERS.contains(&stem).then(|| if stem == "msedge" { "Edge".into() } else { capitalize(stem) })
}

/// Splits a window into where it is ("YouTube") and what it shows ("Rust Tutorial").
fn read_window(w: &Window) -> (Option<String>, Option<String>) {
    let stem = w.exe.to_lowercase();
    let stem = stem.strip_suffix(".exe").unwrap_or(&stem);
    let title = tidy(&w.title);

    if stem == "explorer" && (title.is_empty() || title == "Program Manager") {
        return (Some("Desktop".into()), None);
    }

    let browser = BROWSERS.contains(&stem);
    let known = APPS.iter().find(|(exe, _)| *exe == stem).map(|(_, name)| name.to_string());

    let mut parts = split(&title);
    if browser {
        // Everything from the browser's own name onwards goes, profile name included.
        if let Some(i) = parts.iter().rposition(|p| BROWSER_SUFFIXES.contains(&p.as_str())) {
            parts.truncate(i);
        }
    }
    parts.retain(|p| !NOISE.contains(&p.to_lowercase().as_str()) && !is_email(p));
    if browser {
        if let Some(last) = parts.last_mut() {
            *last = strip_more_pages(last);
        }
    }

    let source = if let Some(name) = known {
        let words: Vec<String> = name.to_lowercase().split(' ').map(String::from).collect();
        if parts.last().is_some_and(|p| {
            let p = p.to_lowercase();
            p.split(' ').count() <= 4
                && (words.iter().any(|w| p.split(' ').any(|x| x == w))
                    || (stem == "code" && p == "visual studio code")
                    || (stem == "explorer" && (p == "file explorer" || p == "مستكشف الملفات")))
        }) {
            parts.pop();
        }
        Some(name)
    } else if parts.len() > 1 && looks_like_a_name(parts.last().unwrap()) {
        parts.pop()
    } else if browser || HOSTS.contains(&stem) || stem.is_empty() {
        None
    } else {
        Some(capitalize(stem))
    };

    if parts.len() > 1 {
        parts.retain(|p| source.as_ref().is_none_or(|s| s.to_lowercase() != p.to_lowercase()));
    }
    parts.truncate(2);
    let subject = parts.iter().map(|p| strip_extension(p)).collect::<Vec<_>>().join(" - ");
    let subject = strip_trailing_count(&subject);
    let lower = subject.to_lowercase();
    let empty = lower.is_empty()
        || EMPTY_TITLES.contains(&lower.as_str())
        || source.as_ref().is_some_and(|s| s.to_lowercase() == lower);
    (source, (!empty).then_some(subject))
}

fn looks_like_a_name(s: &str) -> bool {
    s.chars().count() <= 24 && s.split(' ').count() <= 3
}

/// The line that reads most like a title: big, near the top, a few real words.
fn headline(lines: &[Line], source: Option<&str>) -> Option<String> {
    let mut heights: Vec<f32> = lines.iter().map(|l| l.height).filter(|h| *h > 0.0).collect();
    heights.sort_by(|a, b| a.total_cmp(b));
    let median = heights.get(heights.len() / 2).copied().unwrap_or(1.0);

    let mut best: Option<(f32, String)> = None;
    for line in lines {
        let text = scrub(&tidy(&line.text));
        // A cut-out of a single button or icon may hold one short word.
        let fine = reads_like_words(&text) || (lines.len() <= 3 && is_short_label(&text));
        if !fine || source.is_some_and(|s| s.eq_ignore_ascii_case(&text)) {
            continue;
        }
        let words = text.split(' ').count();
        let score = (line.height / median).min(4.0)
            + (1.0 - line.top.clamp(0.0, 1.0)) * 0.5
            + if (2..=9).contains(&words) { 0.6 } else { 0.0 };
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, text.split(' ').take(9).collect::<Vec<_>>().join(" ")));
        }
    }
    best.map(|(_, t)| t)
}

/// Filters out icons and foreign scripts that text recognition turned into letter soup.
fn reads_like_words(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("http") || lower.contains("www.") || lower.contains(".com") {
        return false;
    }
    let solid = text.chars().filter(|c| !c.is_whitespace()).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 4 || (letters as f32) < solid as f32 * 0.7 {
        return false;
    }
    let words: Vec<&str> = lower.split(' ').collect();
    let good = words.iter().filter(|w| is_wordlike(w)).count();
    good * 3 >= words.len() * 2 && words.iter().any(|w| w.chars().count() >= 4 && is_wordlike(w))
}

fn is_short_label(text: &str) -> bool {
    let words: Vec<String> = text.to_lowercase().split(' ').map(String::from).collect();
    text.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && words.iter().all(|w| w.chars().all(char::is_alphanumeric) && is_wordlike(w))
        && words.iter().any(|w| !w.is_ascii() || w.contains(['a', 'e', 'i', 'o', 'u', 'y']))
}

fn is_wordlike(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric());
    if w.is_empty() {
        return false;
    }
    if w.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    if !w.chars().all(|c| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '.')) {
        return false;
    }
    if w.is_ascii() {
        return w.contains(['a', 'e', 'i', 'o', 'u', 'y']) || (w.len() <= 4 && w.chars().all(|c| c.is_ascii_alphabetic()));
    }
    w.chars().count() >= 2
}

/// Keeps codes, phone and card numbers and email addresses out of file names.
fn scrub(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let words: Vec<&str> = text.split(' ').collect();
    let mut i = 0;
    while i < words.len() {
        // Consecutive number groups count as one number: "4417 1234 5678 9113".
        let mut j = i;
        let mut digits = 0;
        while j < words.len() && is_number_group(words[j]) {
            digits += words[j].chars().filter(|c| c.is_numeric()).count();
            j += 1;
        }
        if j > i {
            if digits < 5 {
                out.extend(&words[i..j]);
            }
            i = j;
            continue;
        }
        if !is_email(words[i]) && words[i].chars().filter(|c| c.is_numeric()).count() < 5 {
            out.push(words[i]);
        }
        i += 1;
    }
    out.join(" ").trim_matches(|c: char| !c.is_alphanumeric() && c != ')' && c != '(').to_string()
}

fn is_number_group(w: &str) -> bool {
    w.chars().any(|c| c.is_numeric())
        && w.chars().all(|c| c.is_numeric() || matches!(c, '-' | '+' | '(' | ')' | '.' | '/' | ':' | ','))
}

fn is_email(s: &str) -> bool {
    s.split(' ').count() == 1 && s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'))
}

/// Makes text safe to use as a Windows file name. `None` when nothing is left.
pub fn clean_file_name(text: &str) -> Option<String> {
    let text = strip_invisible(text).replace(": ", " - ").replace(['/', '\\'], "-");
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.is_numeric());
    let text: String = chars
        .iter()
        .enumerate()
        .map(|(i, c)| match c {
            ':' if digit(i.checked_sub(1)) && digit(Some(i + 1)) => '.', // 5:30
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => *c,
        })
        .collect();
    let mut name = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let len = word.chars().count();
        if count + len + 1 > MAX_CHARS {
            if name.is_empty() {
                name = word.chars().take(MAX_CHARS).collect();
            }
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(word);
        count += len + 1;
    }
    let name = name.trim_end_matches(|c: char| matches!(c, '.' | ' ' | '-' | '–' | '—' | ',' | '|')).trim_start();
    if !name.chars().any(|c| c.is_alphanumeric()) {
        return None;
    }
    let base = name.split('.').next().unwrap_or(name).to_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.ends_with(|c: char| c.is_ascii_digit()));
    Some(if reserved { format!("_{name}") } else { name.to_string() })
}

fn strip_invisible(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'))
        .map(|c| if c == '\u{a0}' || c == '\u{202f}' { ' ' } else { c })
        .collect()
}

/// Single spaces, no unread counters or "edited" dots in front.
fn tidy(s: &str) -> String {
    let s = strip_invisible(s);
    let mut s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let before = s.len();
        s = s.trim_start_matches(['●', '•', '*', '◦', '✳']).trim_start().to_string();
        for (open, close) in [('(', ')'), ('[', ']')] {
            if let Some((n, rest)) = s.strip_prefix(open).and_then(|r| r.split_once(close)) {
                if !n.is_empty() && n.chars().all(|c| c.is_numeric() || c == '+') {
                    s = rest.trim_start().to_string();
                }
            }
        }
        if s.len() == before {
            return s;
        }
    }
}

fn split(title: &str) -> Vec<String> {
    let mut t = title.to_string();
    for sep in SEPARATORS {
        t = t.replace(sep, "\u{1}");
    }
    t.split('\u{1}').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

/// Edge adds "and 5 more pages" to the title.
fn strip_more_pages(s: &str) -> String {
    if let Some(i) = s.rfind(" and ") {
        let rest = &s[i + 5..];
        if rest.starts_with(|c: char| c.is_numeric()) && (rest.ends_with("more page") || rest.ends_with("more pages")) {
            return s[..i].to_string();
        }
    }
    s.to_string()
}

fn strip_trailing_count(s: &str) -> String {
    if let Some((head, n)) = s.strip_suffix(')').and_then(|r| r.rsplit_once(" (")) {
        if !n.is_empty() && n.chars().all(|c| c.is_numeric() || c == ',') && n.len() < 4 {
            return head.to_string();
        }
    }
    s.to_string()
}

fn strip_extension(s: &str) -> String {
    match s.rsplit_once('.') {
        Some((head, ext)) if !head.is_empty() && PLAIN_EXTENSIONS.contains(&ext.to_lowercase().as_str()) => head.to_string(),
        _ => s.to_string(),
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAMP: &str = "2027-01-01 01.13";

    fn win(exe: &str, title: &str) -> Window {
        Window { exe: exe.into(), title: title.into() }
    }
    fn line(text: &str, top: f32, height: f32) -> Line {
        Line { text: text.into(), top, height }
    }
    fn name(exe: &str, title: &str) -> String {
        suggest(Some(&win(exe, title)), &[], STAMP, false).unwrap().name
    }

    #[test]
    fn browser_pages() {
        for (exe, title, want) in [
            ("chrome.exe", "Rust Tutorial - YouTube - Google Chrome", "YouTube - Rust Tutorial"),
            ("chrome.exe", "(3) Rust Tutorial - YouTube - Google Chrome", "YouTube - Rust Tutorial"),
            ("chrome.exe", "Rust Tutorial - YouTube - Google Chrome - Osaid", "YouTube - Rust Tutorial"),
            (
                "msedge.exe",
                "Weekly plan | Notion and 5 more pages - Personal - Microsoft\u{200b} Edge",
                "Notion - Weekly plan",
            ),
            ("firefox.exe", "Pricing — Mozilla Firefox", "Pricing"),
            (
                "chrome.exe",
                "GitHub - fr4gout/glide: A mouse cursor for Windows · GitHub - Google Chrome",
                "GitHub - fr4gout-glide - A mouse cursor for Windows",
            ),
            ("chrome.exe", "Inbox (12) - someone@gmail.com - Gmail - Google Chrome", "Gmail - Inbox"),
        ] {
            assert_eq!(name(exe, title), want, "{title}");
        }
    }

    #[test]
    fn desktop_apps() {
        for (exe, title, want) in [
            ("Code.exe", "● main.rs - tapeshot - Visual Studio Code", "VS Code - main.rs - tapeshot"),
            ("WINWORD.EXE", "Term report.docx  -  Compatibility Mode - Word", "Word - Term report"),
            ("explorer.exe", "Downloads - File Explorer", "Files - Downloads"),
            ("explorer.exe", "Program Manager", "Desktop 2027-01-01 01.13"),
            ("Discord.exe", "#general | Study group - Discord", "Discord - #general - Study group"),
            ("WhatsApp.exe", "WhatsApp", "WhatsApp 2027-01-01 01.13"),
            ("blender.exe", "scene.blend", "Blender - scene.blend"),
            ("ApplicationFrameHost.exe", "Calculator", "Calculator"),
        ] {
            assert_eq!(name(exe, title), want, "{title}");
        }
    }

    #[test]
    fn arabic_titles_stay_readable() {
        assert_eq!(name("chrome.exe", "شرح البرمجة - YouTube - Google Chrome"), "YouTube - شرح البرمجة");
        assert_eq!(name("chrome.exe", "علامة تبويب جديدة - Google Chrome"), "Chrome 2027-01-01 01.13");
    }

    #[test]
    fn text_in_the_picture_fills_in() {
        let lines = [
            line("9:41", 0.01, 12.0),
            line("Meeting moved to Sunday", 0.2, 30.0),
            line("See you there", 0.3, 14.0),
            line("ok", 0.4, 14.0),
        ];
        let s = suggest(Some(&win("WhatsApp.exe", "WhatsApp")), &lines, STAMP, false).unwrap();
        assert_eq!(s, Suggestion { name: "WhatsApp - Meeting moved to Sunday".into(), other: None, source: Some("WhatsApp".into()) });

        let s = suggest(Some(&win("chrome.exe", "Docs - Notion - Google Chrome")), &lines, STAMP, false).unwrap();
        assert_eq!(s.name, "Notion - Docs");
        assert_eq!(s.other.as_deref(), Some("Notion - Meeting moved to Sunday"));

        assert_eq!(suggest(None, &lines, STAMP, false).unwrap().name, "Meeting moved to Sunday");
    }

    #[test]
    fn a_small_cut_out_is_named_after_its_content() {
        let w = win("chrome.exe", "Rust Tutorial - YouTube - Google Chrome");
        let lines = [line("Subscribe", 0.3, 20.0)];
        let s = suggest(Some(&w), &lines, STAMP, true).unwrap();
        assert_eq!((s.name.as_str(), s.other.as_deref()), ("YouTube - Subscribe", Some("YouTube - Rust Tutorial")));
        assert_eq!(suggest(Some(&w), &[], STAMP, true).unwrap().name, "YouTube - Rust Tutorial");
        assert_eq!(suggest(None, &[line("Box", 0.8, 12.0)], STAMP, true).unwrap().name, "Box");
        assert!(title_is_enough(Some(&w)) && !title_is_enough(Some(&win("WhatsApp.exe", "WhatsApp"))));
    }

    #[test]
    fn desktop_icons() {
        let t = |name: &str, kind| Thing { name: name.into(), kind };
        let n = |things: &[Thing]| name_things(things).map(|s| s.name);
        assert_eq!(n(&[t("Box", Kind::App)]).as_deref(), Some("Box app"));
        assert_eq!(n(&[t("LANShare", Kind::Folder)]).as_deref(), Some("LANShare folder"));
        assert_eq!(n(&[t("Recycle Bin", Kind::Other)]).as_deref(), Some("Recycle Bin"));
        assert_eq!(n(&[t("report.pdf", Kind::Other)]).as_deref(), Some("report"));
        let many: Vec<Thing> = ["Box", "Canva", "Affinity", "VALORANT"].iter().map(|x| t(x, Kind::App)).collect();
        assert_eq!(n(&many[..2]).as_deref(), Some("Box and Canva"));
        assert_eq!(n(&many[..3]).as_deref(), Some("Box, Canva and Affinity"));
        assert_eq!(n(&many).as_deref(), Some("Desktop icons"));
        assert_eq!(n(&[]), None);
    }

    #[test]
    fn letter_soup_is_ignored() {
        for junk in ["ö.4.JI | :", "J~l ~ LJL", "_ _ ||", "12:44 98%", "x", "Lp Sg jw qk"] {
            assert_eq!(headline(&[line(junk, 0.1, 20.0)], None), None, "{junk}");
        }
    }

    #[test]
    fn private_details_stay_out() {
        assert_eq!(scrub("Your code is 482913"), "Your code is");
        assert_eq!(scrub("Card 4417 1234 5678 9113 saved"), "Card saved");
        assert_eq!(scrub("Call +966 55 123 4567 now"), "Call now");
        assert_eq!(scrub("Write to a@b.com today"), "Write to today");
        assert_eq!(scrub("Budget 2027 plan"), "Budget 2027 plan");
        for t in ["Bank - Google Chrome (Incognito)", "Bank - [InPrivate] - Microsoft\u{200b} Edge", "Bank — Mozilla Firefox Private Browsing"] {
            let s = suggest(Some(&win("chrome.exe", t)), &[line("Account overview", 0.1, 30.0)], STAMP, false).unwrap();
            assert_eq!(s.name, "Private window 2027-01-01 01.13");
            assert_eq!(s.other, None);
        }
    }

    #[test]
    fn file_names_are_valid() {
        assert_eq!(clean_file_name("a/b: c? <d>|\"e\"*").unwrap(), "a-b - c d e");
        assert_eq!(clean_file_name("Lecture at 5:30?"), Some("Lecture at 5.30".into()));
        assert_eq!(clean_file_name("ends with dots..."), Some("ends with dots".into()));
        assert_eq!(clean_file_name("con"), Some("_con".into()));
        assert_eq!(clean_file_name("COM1.txt"), Some("_COM1.txt".into()));
        assert_eq!(clean_file_name(" ?? "), None);
        assert_eq!(clean_file_name(" - "), None);
        let long = clean_file_name(&"word ".repeat(60)).unwrap();
        assert!(long.chars().count() <= MAX_CHARS && long.ends_with("word"));
        assert!(clean_file_name(&"ا".repeat(300)).unwrap().chars().count() <= MAX_CHARS);
    }

    #[test]
    fn default_names() {
        for n in ["Screenshot 2027-01-01 011300", "Screenshot (47)", "لقطة شاشة 2027-01-01 011300", "Snip"] {
            assert!(has_default_name(n), "{n}");
        }
        for n in ["YouTube - Rust Tutorial", "holiday"] {
            assert!(!has_default_name(n), "{n}");
        }
    }

    #[test]
    fn nothing_to_go_on() {
        assert_eq!(suggest(None, &[], STAMP, false), None);
        assert_eq!(suggest(Some(&Window::default()), &[], STAMP, false), None);
    }
}
