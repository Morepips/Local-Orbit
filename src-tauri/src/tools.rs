//! Tool logic that does not depend on Tauri or Windows, so it is easy to test.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const MAX_MATCHES: usize = 50;
const MAX_ENTRIES: usize = 20_000;
const MAX_DEPTH: usize = 8;
const MAX_SEARCHED_FILE_BYTES: u64 = 512 * 1024;
const SEARCH_TIME_LIMIT: Duration = Duration::from_secs(8);
// Broad discovery should not pull credential stores or generated trees into model context.
pub fn skip_discovery(name: &str, directory: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    let n = lower.as_str();
    if directory {
        return matches!(n, ".git" | ".hg" | ".svn" | ".ssh" | ".aws" | ".azure" | ".gnupg" |
            ".kube" | "node_modules" | "target" | ".venv" | "__pycache__" | "dist" |
            "appdata" | "$recycle.bin" | "target-dev" | ".next" | ".cache");
    }
    matches!(n, ".env" | ".npmrc" | ".pypirc" | ".netrc" | "_netrc" | "id_rsa" |
        "id_ed25519" | "id_ecdsa" | "credentials.json" | "secrets.json" | ".git-credentials")
        || (n.starts_with(".env.") && !matches!(n, ".env.example" | ".env.sample" | ".env.template"))
        || [".pem", ".key", ".pfx", ".p12", ".ppk"].iter().any(|ext| n.ends_with(ext))
}

/// Replace one exact piece of text. It must occur exactly once, so a vague
/// request can never change the wrong place.
pub fn replace_once(content: &str, old: &str, new: &str) -> Result<String, String> {
    if old.is_empty() {
        return Err("old_text cannot be empty.".into());
    }
    // Models send "\n" line endings, while many Windows files use "\r\n".
    let windows_lines = content.contains("\r\n");
    let old = if windows_lines && !old.contains('\r') {
        old.replace('\n', "\r\n")
    } else {
        old.to_string()
    };
    let new = if windows_lines {
        new.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        new.to_string()
    };
    let first = content
        .find(&old)
        .ok_or("old_text was not found. Read the file and copy the text exactly.")?;
    // Search from the next character so overlapping repeats also count.
    let next = first + old.chars().next().map_or(1, char::len_utf8);
    if content[next..].contains(&old) {
        return Err("old_text appears more than once. Include more surrounding text.".into());
    }
    Ok(format!("{}{new}{}", &content[..first], &content[first + old.len()..]))
}

/// Find files by part of their name, by text inside them, or both.
pub fn find_files(
    root: &Path,
    name: Option<&str>,
    text: Option<&str>,
    keep_going: &dyn Fn() -> Result<(), String>,
) -> Result<String, String> {
    let name = name.map(str::to_lowercase).filter(|value| !value.is_empty());
    let text = text.map(str::to_lowercase).filter(|value| !value.is_empty());
    if name.is_none() && text.is_none() {
        return Err("Provide name, text, or both.".into());
    }
    let started = Instant::now();
    let mut pending: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut matches = Vec::new();
    let mut seen = 0;
    let mut stopped_early = false;
    let mut folded = String::new();
    let mut next = 0;
    // Breadth first, so files near the starting folder are found first.
    'search: while next < pending.len() {
        let (folder, depth) = pending[next].clone();
        next += 1;
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        for entry in entries.filter_map(Result::ok) {
            keep_going()?;
            seen += 1;
            if seen > MAX_ENTRIES || matches.len() >= MAX_MATCHES || started.elapsed() > SEARCH_TIME_LIMIT {
                stopped_early = true;
                break 'search;
            }
            // Links are skipped so a search cannot loop or leave the folder.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().to_lowercase();
            if skip_discovery(&file_name, kind.is_dir()) { continue; }
            let path = entry.path();
            if kind.is_dir() {
                if file_name.starts_with('.') {
                    continue;
                }
                if depth < MAX_DEPTH {
                    pending.push((path, depth + 1));
                } else {
                    stopped_early = true;
                }
                continue;
            }
            if name.as_ref().is_some_and(|wanted| !file_name.contains(wanted)) {
                continue;
            }
            let Some(wanted) = text.as_ref() else {
                matches.push(display_path(&path));
                continue;
            };
            if entry.metadata().map_or(true, |data| data.len() > MAX_SEARCHED_FILE_BYTES) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else { continue };
            if let Some((number, line)) = content
                .lines()
                .enumerate()
                .find(|(_, line)| contains_folded(line, wanted, &mut folded))
            {
                let snippet: String = line.trim().chars().take(160).collect();
                matches.push(format!("{}:{}: {snippet}", display_path(&path), number + 1));
            }
        }
    }
    let mut output = if matches.is_empty() { "No matches.".to_string() } else { matches.join("\n") };
    if stopped_early {
        output.push_str("\n[search stopped at its limit; use a narrower folder for complete results]");
    }
    Ok(output)
}

// Reuse one buffer across ASCII lines. Preserve Unicode lowercase semantics.
fn contains_folded(line: &str, wanted: &str, folded: &mut String) -> bool {
    if !line.is_ascii() {
        return line.to_lowercase().contains(wanted);
    }
    if !line.bytes().any(|b| b.is_ascii_uppercase()) {
        return line.contains(wanted);
    }
    folded.clear();
    folded.push_str(line);
    folded.make_ascii_lowercase();
    folded.contains(wanted)
}

fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

/// The app part of a title such as "notes - Notepad". Titles change while an
/// app is used, so this is the fallback when the full title no longer matches.
pub fn app_name_from_title(title: &str) -> Option<&str> {
    title
        .rsplit_once(" - ")
        .map(|(_, app)| app.trim())
        .filter(|app| !app.is_empty())
}

/// A rectangle as x, y, width, height.
pub type Rect = (u32, u32, u32, u32);

#[derive(Debug, PartialEq)]
pub struct CapturePlan {
    /// Pixels to cut from the captured image.
    pub source: Rect,
    /// Size of the image shown to the model.
    pub preview: (u32, u32),
    /// The same area on the display, used to map clicks back.
    pub display: Rect,
}

/// The part of a window that lies on one display, relative to that display.
/// `window` is left, top, right, bottom and `monitor` is x, y, width, height.
pub fn window_on_display(window: (i32, i32, i32, i32), monitor: (i32, i32, u32, u32)) -> Option<Rect> {
    let left = window.0.max(monitor.0);
    let top = window.1.max(monitor.1);
    let right = window.2.min(monitor.0.saturating_add(monitor.2 as i32));
    let bottom = window.3.min(monitor.1.saturating_add(monitor.3 as i32));
    (right - left >= 16 && bottom - top >= 16).then(|| {
        ((left - monitor.0) as u32, (top - monitor.1) as u32, (right - left) as u32, (bottom - top) as u32)
    })
}

fn scaled(value: u32, to: u32, from: u32) -> u32 {
    (value as f64 * to as f64 / from as f64).round() as u32
}

fn scaled_rect(rect: Rect, to: (u32, u32), from: (u32, u32)) -> Rect {
    let x = scaled(rect.0, to.0, from.0).min(to.0.saturating_sub(1));
    let y = scaled(rect.1, to.1, from.1).min(to.1.saturating_sub(1));
    let w = scaled(rect.2, to.0, from.0).max(1).min(to.0 - x);
    let h = scaled(rect.3, to.1, from.1).max(1).min(to.1 - y);
    (x, y, w, h)
}

/// Work out what to capture. `base` is the whole display or one window, in
/// display pixels. `region` is a zoom rectangle in the preview coordinates of
/// that base.
pub fn plan_capture(
    image: (u32, u32),
    display: (u32, u32),
    base: Rect,
    region: Option<[u32; 4]>,
) -> Result<CapturePlan, String> {
    if image.0 == 0 || image.1 == 0 || display.0 == 0 || display.1 == 0 {
        return Err("The display reported an empty size.".into());
    }
    let base_source = scaled_rect(base, image, display);
    let (_, _, source_w, source_h) = base_source;
    let scale = (1600.0 / source_w as f64).min(1100.0 / source_h as f64).min(1.0);
    let preview = (
        ((source_w as f64 * scale).round() as u32).max(1),
        ((source_h as f64 * scale).round() as u32).max(1),
    );
    let Some([x, y, w, h]) = region else {
        return Ok(CapturePlan { source: base_source, preview, display: base });
    };
    if w < 16 || h < 16 {
        return Err("The zoom region must be at least 16 by 16 preview pixels.".into());
    }
    if x >= preview.0 || y >= preview.1 {
        return Err(format!(
            "The zoom region starts outside the capture. region is measured in the screenshot pixels you were shown, not in screen or accessibility coordinates. Valid x is 0 through {}, and y is 0 through {}.",
            preview.0 - 1,
            preview.1 - 1
        ));
    }
    let wanted = (x, y, w.min(preview.0 - x), h.min(preview.1 - y));
    let inner = scaled_rect(wanted, (source_w, source_h), preview);
    let on_display = scaled_rect(wanted, (base.2, base.3), preview);
    let zoom = (1000.0 / inner.2 as f64).min(800.0 / inner.3 as f64).min(2.0);
    Ok(CapturePlan {
        source: (base_source.0 + inner.0, base_source.1 + inner.1, inner.2, inner.3),
        preview: (
            ((inner.2 as f64 * zoom).round() as u32).max(1),
            ((inner.3 as f64 * zoom).round() as u32).max(1),
        ),
        display: (base.0 + on_display.0, base.1 + on_display.1, on_display.2, on_display.3),
    })
}

fn normalized_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Check text read back from a control after typing into it.
/// `before` is what the control held before typing.
pub fn typed_text_landed(typed: &str, before: &str, after: &str, replaced: bool) -> bool {
    let typed = normalized_lines(typed);
    let after = normalized_lines(after);
    if replaced {
        return after.trim_end_matches('\n') == typed.trim_end_matches('\n');
    }
    // Counting matches avoids passing on text that was already there.
    after.matches(&typed).count() > normalized_lines(before).matches(&typed).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_reference_across_reused_lines() {
        let mut buf = String::new();
        for line in ["ORBIT file", "A", "", "orbit", "ÉCOLE", "ΟΣ", "你", "long Line"] {
            for query in ["orbit", "a", "é", "ος", "你", "line", "file"] {
                assert_eq!(contains_folded(line, query, &mut buf), line.to_lowercase().contains(query));
            }
        }
    }

    #[test]
    fn edit_changes_only_a_unique_match() {
        assert_eq!(replace_once("a b c", "b", "x").unwrap(), "a x c");
        assert!(replace_once("a b b", "b", "x").is_err());
        assert!(replace_once("aaa", "aa", "x").is_err());
        assert!(replace_once("abc", "z", "x").is_err());
        assert!(replace_once("abc", "", "x").is_err());
    }

    #[test]
    fn edit_keeps_windows_line_endings() {
        assert_eq!(replace_once("a\r\nb\r\n", "a\r\nb", "c\nd").unwrap(), "c\r\nd\r\n");
        assert_eq!(replace_once("one\r\ntwo\r\n", "one\ntwo", "1\n2").unwrap(), "1\r\n2\r\n");
    }

    #[test]
    fn typed_text_check_catches_the_notepad_garble() {
        let typed = "apple\nbanana\ncherry";
        assert!(typed_text_landed(typed, "", "apple\rbanana\rcherry", false));
        assert!(!typed_text_landed(typed, "", "apple\raaaana\rcherry", false));
        assert!(!typed_text_landed(typed, typed, typed, false));
        assert!(!typed_text_landed("new", "", "old new", true));
    }

    #[test]
    fn stale_title_falls_back_to_the_app_name() {
        assert_eq!(app_name_from_title("Untitled - Notepad"), Some("Notepad"));
        assert_eq!(app_name_from_title("Notepad"), None);
    }

    #[test]
    fn full_screen_plan_matches_the_ultrawide_preview() {
        let plan = plan_capture((3440, 1440), (3440, 1440), (0, 0, 3440, 1440), None).unwrap();
        assert_eq!(plan.preview, (1600, 670));
        assert_eq!(plan.display, (0, 0, 3440, 1440));
    }

    #[test]
    fn window_plan_stays_sharp_and_maps_zoom_inside_the_window() {
        let base = window_on_display((2000, 100, 3000, 900), (0, 0, 3440, 1440)).unwrap();
        let plan = plan_capture((3440, 1440), (3440, 1440), base, None).unwrap();
        assert_eq!(plan.preview, (1000, 800));
        let zoom = plan_capture((3440, 1440), (3440, 1440), base, Some([100, 200, 300, 100])).unwrap();
        assert_eq!(zoom.display, (2100, 300, 300, 100));
        assert_eq!(zoom.source, (2100, 300, 300, 100));
    }

    #[test]
    fn window_rect_is_clipped_to_a_second_monitor() {
        assert_eq!(window_on_display((-1930, -8, -1000, 500), (-1920, 0, 1920, 1080)), Some((0, 0, 920, 500)));
        assert_eq!(window_on_display((10, 10, 500, 500), (-1920, 0, 1920, 1080)), None);
    }

    #[test]
    fn search_finds_names_and_text_but_skips_dependency_folders() {
        let root = std::env::temp_dir().join(format!("orbit-search-{}", std::process::id()));
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::create_dir_all(root.join("notes")).unwrap();
        fs::write(root.join("notes/todo.txt"), "first\nBuy Milk\n").unwrap();
        fs::write(root.join("node_modules/todo.txt"), "milk").unwrap();
        fs::write(root.join(".env.local"), "milk").unwrap();
        let by_text = find_files(&root, None, Some("milk"), &|| Ok(())).unwrap();
        assert!(by_text.contains(":2: Buy Milk"));
        assert!(!by_text.contains("node_modules") && !by_text.contains(".env.local"));
        assert!(find_files(&root, Some("todo"), None, &|| Ok(())).unwrap().ends_with("todo.txt"));
        assert!(find_files(&root, None, None, &|| Ok(())).is_err());
        assert!(find_files(&root, Some("todo"), None, &|| Err("Stopped".into())).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
