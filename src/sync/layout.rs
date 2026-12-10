//! How notes are laid out in the bucket — readable by people, not just the app:
//!
//! ```text
//! <prefix>/
//!   README.md                    what this folder is
//!   notes/<Folder>/<Title>.md    one Markdown file per note
//!   trash/<Title>.md             notes in the trash
//!   images/<name>                pasted images (notes link to them relatively)
//!   manifest.json                structure only: folder order and colours, note ids,
//!                                timestamps, content hashes, trash, deletions
//! ```
//!
//! The manifest has the same shape as the app's notes.json, except that each
//! note's `text` is replaced by `file` (its path above) and `hash` (SHA-256 of
//! that file's bytes).

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::s3::sha256_hex;

pub const MANIFEST: &str = "manifest.json";
/// The single-file format used before; migrated automatically.
pub const LEGACY: &str = "notes.json";
pub const README: &str = "README.md";
const FORMAT: &str = "floatnotes/2";
const TITLE_MAX: usize = 60;

pub const README_TEXT: &str = "# FloatNotes\n\n\
This folder is synced by [FloatNotes](https://github.com/mason276752/floatnotes).\n\n\
- `notes/<folder>/<title>.md` — one Markdown file per note\n\
- `trash/` — notes in the FloatNotes trash\n\
- `images/` — images used by the notes\n\
- `manifest.json` — folder order, colours and other details the app needs\n\n\
Editing a note's `.md` file here is fine: FloatNotes picks the change up on its next sync.\n\
New `.md` files added under `notes/<folder>/` are imported as notes.\n\n\
這個資料夾由 FloatNotes 同步：每則筆記都是 `notes/<資料夾>/<標題>.md`，可以直接閱讀；\
在這裡修改 `.md` 檔，下次同步時會回到 App 裡。\n";

/// A note file to write.
pub struct FileOut {
    pub name: String,
    pub bytes: Vec<u8>,
    pub hash: String,
    pub text: String,
}

// ---------------------------------------------------------------- note files

/// Note text -> file content: image links made relative to the file, trailing newline.
pub fn to_file(text: &str, depth: usize) -> String {
    let images = format!("]({}images/", "../".repeat(depth));
    let mut out = text.replace("](img/", &images);
    out.push('\n');
    out
}

/// File content -> note text (inverse of `to_file`, also accepts files written by hand).
pub fn from_file(content: &str) -> String {
    let text = content.strip_suffix("\r\n").or_else(|| content.strip_suffix('\n')).unwrap_or(content);
    text.replace("](../../images/", "](img/").replace("](../images/", "](img/")
}

/// First meaningful line of a note, without Markdown syntax.
pub fn title_of(text: &str) -> String {
    let mut in_fence = false;
    for raw in text.lines() {
        let mut l = raw.trim();
        if l.starts_with("```") || l.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || l.is_empty() {
            continue;
        }
        // Block markers: headings, quotes, list bullets / numbers, task boxes.
        loop {
            let before = l;
            l = l.trim_start_matches('#').trim_start();
            l = l.strip_prefix('>').unwrap_or(l).trim_start();
            for m in ["- ", "* ", "+ ", "[ ] ", "[x] ", "[X] "] {
                l = l.strip_prefix(m).unwrap_or(l);
            }
            let digits = l.chars().take_while(char::is_ascii_digit).count();
            if digits > 0 && (l[digits..].starts_with(". ") || l[digits..].starts_with(") ")) {
                l = &l[digits + 2..];
            }
            if l == before {
                break;
            }
        }
        let head: String = l.chars().take(4 * TITLE_MAX).collect();
        let t = strip_inline(&head);
        let t = t.trim().trim_matches(|c| c == '|' || c == ' ');
        if t.is_empty() || t.chars().all(|c| matches!(c, '-' | '*' | '_' | '=' | ' ' | '|' | ':')) {
            continue;
        }
        return t.chars().take(TITLE_MAX).collect::<String>().trim().to_string();
    }
    String::new()
}

/// Drop images and footnote refs, keep link text, remove emphasis markers and escapes.
fn strip_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let rest: String = chars[i..].iter().collect();
        if c == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if (c == '!' && rest.starts_with("![")) || (c == '[' && rest.starts_with("[^")) {
            // ![alt](src) or [^note]: skip entirely
            let close = if c == '!' { rest.find(')') } else { rest.find(']') };
            if let Some(end) = close {
                i += rest[..=end].chars().count();
                continue;
            }
        }
        if c == '['
            && let Some(mid) = rest.find("](")
            && let Some(end) = rest[mid..].find(')')
        {
            out.push_str(&rest[1..mid]);
            i += rest[..mid + end + 1].chars().count();
            continue;
        }
        if matches!(c, '*' | '`') || ((c == '~' || c == '=') && chars.get(i + 1) == Some(&c)) {
            i += if c == '~' || c == '=' { 2 } else { 1 };
            continue;
        }
        out.push(c);
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A safe, readable file / folder name.
pub fn sanitize(s: &str, fallback: &str) -> String {
    let cleaned: String =
        s.chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                    '-'
                } else {
                    c
                }
            })
            .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = cleaned.trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
    let cleaned: String = cleaned.chars().take(TITLE_MAX).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() { fallback.to_string() } else { cleaned.to_string() }
}

// ---------------------------------------------------------------- walking documents

/// (folder index or None for trash, position) of every note in a document.
pub fn note_slots(doc: &Value) -> Vec<(Option<usize>, usize)> {
    let mut out = Vec::new();
    if let Some(folders) = doc["folders"].as_array() {
        for (fi, f) in folders.iter().enumerate() {
            for ni in 0..f["notes"].as_array().map_or(0, Vec::len) {
                out.push((Some(fi), ni));
            }
        }
    }
    for ti in 0..doc["trash"].as_array().map_or(0, Vec::len) {
        out.push((None, ti));
    }
    out
}

pub fn note_at(doc: &mut Value, slot: (Option<usize>, usize)) -> &mut Value {
    match slot {
        (Some(fi), ni) => &mut doc["folders"][fi]["notes"][ni],
        (None, ti) => &mut doc["trash"][ti]["note"],
    }
}

pub fn for_each_note(doc: &mut Value, mut f: impl FnMut(&mut Value)) {
    for slot in note_slots(doc) {
        f(note_at(doc, slot));
    }
}

/// note id -> file, from a manifest.
pub fn files_by_id(manifest: &Value) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut m = manifest.clone();
    for_each_note(&mut m, |n| {
        if let (Some(id), Some(file)) = (n["id"].as_str(), n["file"].as_str()) {
            out.insert(id.to_string(), file.to_string());
        }
    });
    out
}

// ---------------------------------------------------------------- building a manifest

/// The app's document -> (manifest, note files). Files keep their previous
/// names when the note's folder and title still match, so renames only happen
/// when the title or folder really changed.
pub fn build(doc: &Value, previous: &HashMap<String, String>) -> (Value, Vec<FileOut>) {
    let mut manifest = doc.clone();
    if let Some(obj) = manifest.as_object_mut() {
        obj.insert("format".into(), Value::from(FORMAT));
    }

    // One directory per folder, unique (case-insensitively) in folder order.
    let mut dirs: Vec<String> = Vec::new();
    let mut taken_dirs = HashSet::new();
    for f in doc["folders"].as_array().into_iter().flatten() {
        let base = sanitize(f["name"].as_str().unwrap_or(""), "Notes");
        let mut dir = base.clone();
        let mut n = 2;
        while !taken_dirs.insert(dir.to_lowercase()) {
            dir = format!("{base} {n}");
            n += 1;
        }
        dirs.push(format!("notes/{dir}"));
    }

    struct Slot {
        at: (Option<usize>, usize),
        dir: String,
        stem: String,
        id: String,
        text: String,
        name: Option<String>,
    }
    let mut slots: Vec<Slot> = note_slots(&manifest)
        .into_iter()
        .map(|at| {
            let note = note_at(&mut manifest, at);
            let text = note["text"].as_str().unwrap_or("").to_string();
            Slot {
                at,
                dir: at.0.map_or_else(|| "trash".to_string(), |fi| dirs[fi].clone()),
                stem: sanitize(&title_of(&text), "Untitled"),
                id: note["id"].as_str().unwrap_or("").to_string(),
                text,
                name: None,
            }
        })
        .collect();

    let mut taken: HashSet<String> = HashSet::new();
    // Pass 1: keep previous names that still fit ("Title.md" or "Title 2.md" in the same directory).
    for s in &mut slots {
        let Some(prev) = previous.get(&s.id) else { continue };
        let Some(prev_stem) = prev.strip_prefix(&format!("{}/", s.dir)).and_then(|r| r.strip_suffix(".md")) else {
            continue;
        };
        let fits = prev_stem == s.stem
            || prev_stem
                .strip_prefix(&format!("{} ", s.stem))
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if fits && !prev_stem.contains('/') && taken.insert(prev.to_lowercase()) {
            s.name = Some(prev.clone());
        }
    }
    // Pass 2: everything else gets "<dir>/<Title>.md", numbered when taken.
    for s in &mut slots {
        if s.name.is_some() {
            continue;
        }
        let mut name = format!("{}/{}.md", s.dir, s.stem);
        let mut n = 2;
        while !taken.insert(name.to_lowercase()) {
            name = format!("{}/{} {n}.md", s.dir, s.stem);
            n += 1;
        }
        s.name = Some(name);
    }

    let mut files = Vec::with_capacity(slots.len());
    for s in slots {
        let name = s.name.expect("assigned above");
        let depth = name.matches('/').count();
        let bytes = to_file(&s.text, depth).into_bytes();
        let hash = sha256_hex(&bytes);
        if let Some(note) = note_at(&mut manifest, s.at).as_object_mut() {
            note.remove("text");
            note.insert("file".into(), Value::from(name.clone()));
            note.insert("hash".into(), Value::from(hash.clone()));
        }
        files.push(FileOut { name, bytes, hash, text: s.text });
    }
    (manifest, files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn titles() {
        assert_eq!(title_of("# 會議 **記錄**\nbody"), "會議 記錄");
        assert_eq!(title_of("\n\n- [ ] buy [milk](https://x.y) ![](img/a.png)"), "buy milk");
        assert_eq!(title_of("```js\ncode\n```\n> 1. real title[^1]"), "real title");
        assert_eq!(title_of("---\n| a | b |\n|---|---|"), "a | b");
        assert_eq!(title_of("a \\*literal\\* ~~gone~~ ==hi=="), "a *literal* gone hi");
        assert_eq!(title_of(""), "");
    }

    #[test]
    fn names() {
        assert_eq!(sanitize("a/b: c?", "x"), "a-b- c-");
        assert_eq!(sanitize("  ..hidden  ", "x"), "hidden");
        assert_eq!(sanitize("", "Untitled"), "Untitled");
        assert_eq!(sanitize(&"長".repeat(100), "x").chars().count(), TITLE_MAX);
    }

    #[test]
    fn file_round_trip() {
        let text = "pic ![](img/a-1.png)\nend";
        let file = to_file(text, 2);
        assert_eq!(file, "pic ![](../../images/a-1.png)\nend\n");
        assert_eq!(from_file(&file), text);
        assert_eq!(from_file(&to_file(text, 1)), text);
        assert_eq!(from_file(&to_file("ends with newline\n", 2)), "ends with newline\n");
        assert_eq!(from_file("written by hand"), "written by hand");
    }

    fn doc() -> Value {
        json!({ "version": 1, "modified": 5, "tombstones": {}, "folders": [
            { "id": "f1", "name": "Work", "notes": [
                { "id": "a", "text": "Plan\nmore" }, { "id": "b", "text": "Plan" }, { "id": "c", "text": "" } ] },
            { "id": "f2", "name": "work", "notes": [ { "id": "d", "text": "# 中文" } ] } ],
            "trash": [ { "id": "t", "folderId": "f1", "note": { "id": "e", "text": "Old" } } ] })
    }

    #[test]
    fn build_names_files_and_strips_text() {
        let (manifest, files) = build(&doc(), &HashMap::new());
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "notes/Work/Plan.md",
                "notes/Work/Plan 2.md",
                "notes/Work/Untitled.md",
                "notes/work 2/中文.md",
                "trash/Old.md"
            ]
        );
        assert_eq!(manifest["format"], FORMAT);
        assert_eq!(manifest["folders"][0]["notes"][0]["file"], "notes/Work/Plan.md");
        assert!(manifest["folders"][0]["notes"][0].get("text").is_none());
        assert_eq!(manifest["folders"][0]["notes"][0]["hash"], sha256_hex(b"Plan\nmore\n"));
        assert_eq!(files[0].bytes, b"Plan\nmore\n");
    }

    #[test]
    fn build_keeps_previous_names() {
        // "b" was previously "Plan.md" and "a" was "Plan 2.md": swapping would cause needless renames.
        let previous: HashMap<String, String> =
            [("b", "notes/Work/Plan.md"), ("a", "notes/Work/Plan 2.md"), ("d", "notes/Work/中文.md")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
        let (_, files) = build(&doc(), &previous);
        let by_name: HashMap<&str, &str> = files.iter().map(|f| (f.name.as_str(), f.text.as_str())).collect();
        assert_eq!(by_name["notes/Work/Plan.md"], "Plan");
        assert_eq!(by_name["notes/Work/Plan 2.md"], "Plan\nmore");
        // "d" moved to another folder, so it is renamed into that folder's directory.
        assert_eq!(by_name["notes/work 2/中文.md"], "# 中文");
    }

    #[test]
    fn files_by_id_reads_manifest() {
        let (manifest, _) = build(&doc(), &HashMap::new());
        let map = files_by_id(&manifest);
        assert_eq!(map["e"], "trash/Old.md");
        assert_eq!(map.len(), 5);
    }
}
