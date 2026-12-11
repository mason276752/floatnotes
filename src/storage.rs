//! On-disk persistence: notes, settings, pasted images, daily backups and the
//! "launch at login" LaunchAgent.
//!
//! Layout (default `~/Library/Application Support/FloatNotes`, override with
//! the `FLOATNOTES_DATA_DIR` environment variable):
//!
//! ```text
//! notes.json        folders, notes and trash (owned by the web UI, opaque here)
//! settings.json     typed `Settings`
//! images/           pasted / dropped images, referenced from notes as img/<name>
//! backups/          one copy of notes.json per day, last 14 kept
//! themes/           SideNotes-compatible themes (*.sntheme, JSON), read by the web UI
//! ```

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const LAUNCH_AGENT_LABEL: &str = "app.floatnotes.launcher";
const BACKUPS_KEPT: usize = 14;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// "dark" | "light" | "system"
    pub theme: String,
    /// "s" | "m" | "l"
    pub font_size: String,
    /// "right" | "left"
    pub side: String,
    /// Width of the panel cards, in points.
    pub width: f64,
    /// Opacity of the whole panel, MIN_OPACITY ..= 1.0.
    pub opacity: f64,
    /// A two-finger swipe inwards with the pointer on the screen edge opens the panel.
    #[serde(alias = "revealOnHover")]
    pub edge_swipe: bool,
    /// Slide the panel out when another app is clicked.
    pub hide_on_blur: bool,
    /// Show a small pull tab on the screen edge while the panel is hidden.
    pub show_handle: bool,
    /// Vertical position of the pull tab, 0.0 (bottom) ..= 1.0 (top).
    pub handle_position: f64,
    /// Global shortcut in global-hotkey syntax, e.g. "Control+Alt+KeyN". Empty = none.
    pub hotkey: String,
    pub launch_at_login: bool,
    /// UI language: "zh-TW" | "zh-CN" | "en" | "ja".
    pub language: String,
    /// Note editor: "rich" (what you see is what you get) | "markdown" (source).
    pub editor_mode: String,
    /// File name of the SideNotes theme in themes/ to use; empty = the built-in look.
    pub color_theme: String,
    pub sync: SyncSettings,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncSettings {
    pub enabled: bool,
    /// Where to sync: "s3" or "git" (one at a time).
    pub provider: String,
    /// e.g. https://s3.us-east-1.amazonaws.com, https://<account>.r2.cloudflarestorage.com, http://localhost:9000
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    /// Folder inside the bucket.
    pub prefix: String,
    pub access_key: String,
    /// https://endpoint/bucket/key instead of https://bucket.endpoint/key.
    pub path_style: bool,
    /// Minutes between automatic syncs; 0 = only after edits and on demand.
    pub interval_min: u32,
    /// Git: the notes folder (a git working tree FloatNotes keeps the notes in).
    pub git_dir: String,
    /// Git: remote URL; empty = commit locally only.
    pub git_remote: String,
    pub git_branch: String,
}

impl Default for SyncSettings {
    fn default() -> Self {
        SyncSettings {
            enabled: false,
            endpoint: String::new(),
            region: "us-east-1".into(),
            bucket: String::new(),
            prefix: "floatnotes".into(),
            access_key: String::new(),
            path_style: true,
            interval_min: 5,
            provider: "s3".into(),
            git_dir: String::new(),
            git_remote: String::new(),
            git_branch: "main".into(),
        }
    }
}

pub const LANGUAGES: [&str; 4] = ["zh-TW", "zh-CN", "en", "ja"];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "dark".into(),
            font_size: "m".into(),
            side: "right".into(),
            width: 330.0,
            opacity: 1.0,
            edge_swipe: true,
            hide_on_blur: true,
            show_handle: true,
            handle_position: 0.5,
            hotkey: "Control+Alt+KeyN".into(),
            launch_at_login: false,
            language: "zh-TW".into(),
            editor_mode: "rich".into(),
            color_theme: String::new(),
            sync: SyncSettings::default(),
        }
    }
}

impl Settings {
    pub const MIN_WIDTH: f64 = 260.0;
    pub const MAX_WIDTH: f64 = 640.0;
    pub const MIN_OPACITY: f64 = 0.3;

    pub fn sanitized(mut self) -> Self {
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            self.theme = "dark".into();
        }
        if !matches!(self.font_size.as_str(), "s" | "m" | "l") {
            self.font_size = "m".into();
        }
        if self.side != "left" {
            self.side = "right".into();
        }
        if !self.width.is_finite() {
            self.width = Settings::default().width;
        }
        self.width = self.width.clamp(Self::MIN_WIDTH, Self::MAX_WIDTH).round();
        if !self.opacity.is_finite() {
            self.opacity = 1.0;
        }
        self.opacity = self.opacity.clamp(Self::MIN_OPACITY, 1.0);
        if !self.handle_position.is_finite() {
            self.handle_position = 0.5;
        }
        self.handle_position = self.handle_position.clamp(0.0, 1.0);
        if !LANGUAGES.contains(&self.language.as_str()) {
            self.language = "zh-TW".into();
        }
        if self.editor_mode != "markdown" {
            self.editor_mode = "rich".into();
        }
        if !self.color_theme.is_empty() && !is_theme_name(&self.color_theme) {
            self.color_theme.clear();
        }
        let s = &mut self.sync;
        s.endpoint = s.endpoint.trim().trim_end_matches('/').to_string();
        s.region = s.region.trim().to_string();
        s.bucket = s.bucket.trim().to_string();
        s.prefix = s.prefix.trim().trim_matches('/').to_string();
        s.access_key = s.access_key.trim().to_string();
        s.interval_min = s.interval_min.min(24 * 60);
        if s.provider != "git" {
            s.provider = "s3".into();
        }
        s.git_dir = s.git_dir.trim().to_string();
        s.git_remote = s.git_remote.trim().to_string();
        s.git_branch = s.git_branch.trim().to_string();
        if s.git_branch.is_empty() {
            s.git_branch = "main".into();
        }
        self
    }

    pub fn left(&self) -> bool {
        self.side == "left"
    }
}

pub struct Storage {
    pub dir: PathBuf,
}

impl Storage {
    pub fn default_dir() -> PathBuf {
        match std::env::var_os("FLOATNOTES_DATA_DIR") {
            Some(d) => PathBuf::from(d),
            None => home().join("Library/Application Support/FloatNotes"),
        }
    }

    pub fn open() -> std::io::Result<Self> {
        let dir = Self::default_dir();
        fs::create_dir_all(dir.join("images"))?;
        fs::create_dir_all(dir.join("backups"))?;
        Ok(Storage { dir })
    }

    pub fn images_dir(&self) -> PathBuf {
        self.dir.join("images")
    }

    /// Unix socket used by a second launch to remote-control the running one.
    /// sun_path is limited to 104 bytes on macOS, so very long data paths fall
    /// back to a short per-user path in /tmp.
    pub fn socket_path(&self) -> PathBuf {
        Self::socket_path_for(&self.dir)
    }

    pub fn socket_path_for(dir: &Path) -> PathBuf {
        let preferred = dir.join(".floatnotes.sock");
        if preferred.as_os_str().len() < 100 {
            return preferred;
        }
        use std::os::unix::fs::MetadataExt;
        let uid = fs::metadata(home()).map(|m| m.uid()).unwrap_or(0);
        let mut hash: u32 = 0x811c_9dc5;
        for b in dir.as_os_str().as_encoded_bytes() {
            hash = (hash ^ u32::from(*b)).wrapping_mul(0x0100_0193);
        }
        PathBuf::from(format!("/tmp/floatnotes-{uid}-{hash:08x}.sock"))
    }

    /// Hold an exclusive lock for as long as the returned file lives.
    /// `Ok(None)` means another instance already holds it.
    pub fn lock_instance(&self) -> std::io::Result<Option<fs::File>> {
        let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.dir.join(".lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }

    fn notes_path(&self) -> PathBuf {
        self.dir.join("notes.json")
    }

    fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    pub fn is_first_run(&self) -> bool {
        !self.notes_path().exists()
    }

    /// `Value::Null` when there is no notes file yet (the UI then seeds a welcome folder).
    pub fn load_notes(&self) -> Value {
        let path = self.notes_path();
        match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(v) => v,
                Err(err) => {
                    // Never silently overwrite a file we failed to parse.
                    let aside = self.dir.join(format!("notes.corrupt-{}.json", unix_secs()));
                    let _ = fs::copy(&path, &aside);
                    eprintln!("floatnotes: notes.json unreadable ({err}); copied to {}", aside.display());
                    Value::Null
                }
            },
            Err(_) => Value::Null,
        }
    }

    pub fn save_notes(&self, data: &Value) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(data).map_err(std::io::Error::other)?;
        write_atomic(&self.notes_path(), &bytes)
    }

    pub fn load_settings(&self) -> Settings {
        fs::read(self.settings_path())
            .ok()
            .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
            .unwrap_or_default()
            .sanitized()
    }

    pub fn save_settings(&self, s: &Settings) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(s).map_err(std::io::Error::other)?;
        write_atomic(&self.settings_path(), &bytes)
    }

    /// Copy notes.json into backups/notes-YYYY-MM-DD.json once per day and prune old copies.
    pub fn daily_backup(&self) {
        let src = self.notes_path();
        if !src.exists() {
            return;
        }
        let dir = self.dir.join("backups");
        let target = dir.join(format!("notes-{}.json", ymd(unix_secs())));
        if !target.exists() {
            let _ = fs::copy(&src, &target);
        }
        if let Ok(rd) = fs::read_dir(&dir) {
            let mut files: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("notes-")))
                .collect();
            files.sort();
            while files.len() > BACKUPS_KEPT {
                let _ = fs::remove_file(files.remove(0));
            }
        }
    }

    /// Store an image the user pasted or dropped. Returns the file name to reference as `img/<name>`.
    pub fn save_image(&self, name: &str, bytes: &[u8]) -> std::io::Result<String> {
        let name = safe_file_name(name).ok_or_else(|| std::io::Error::other("bad image name"))?;
        let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "tiff" | "bmp") {
            return Err(std::io::Error::other("unsupported image type"));
        }
        write_atomic(&self.images_dir().join(&name), bytes)?;
        Ok(name)
    }

    pub fn load_json(&self, name: &str) -> Option<Value> {
        fs::read(self.dir.join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    // ------------------------------------------------------------ themes

    pub fn themes_dir(&self) -> PathBuf {
        self.dir.join("themes")
    }

    /// Installed themes, by file name.
    pub fn list_themes(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.themes_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| is_theme_name(n))
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }

    /// Path of an installed theme, if `name` is a plain theme file name.
    pub fn theme_path(&self, name: &str) -> Option<PathBuf> {
        is_theme_name(name).then(|| self.themes_dir().join(name))
    }

    /// Copy a theme in (e.g. a dropped file) after checking it parses; returns
    /// the file name it was saved under.
    pub fn install_theme(&self, name: &str, content: &str) -> Result<String, String> {
        parse_theme(content)?;
        let base = Path::new(name).file_name().and_then(|s| s.to_str()).unwrap_or_default();
        let stem = if base.to_lowercase().ends_with(".sntheme") {
            &base[..base.len() - ".sntheme".len()]
        } else {
            base.rsplit_once('.').map_or(base, |(stem, _)| stem)
        };
        let stem: String = stem.chars().filter(|c| !matches!(c, '/' | '\\' | ':') && !c.is_control()).collect();
        let stem = stem.trim().trim_start_matches('.');
        let file = format!("{}.sntheme", if stem.is_empty() { "Theme" } else { stem });
        if !is_theme_name(&file) {
            return Err("unusable file name".into());
        }
        fs::create_dir_all(self.themes_dir()).map_err(|e| e.to_string())?;
        write_atomic(&self.themes_dir().join(&file), content.as_bytes()).map_err(|e| e.to_string())?;
        Ok(file)
    }

    pub fn save_json<T: Serialize>(&self, name: &str, value: &T) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
        write_atomic(&self.dir.join(name), &bytes)
    }

    pub fn remove(&self, name: &str) {
        let _ = fs::remove_file(self.dir.join(name));
    }

    /// Used by the `floatnotes://` scheme handler, which runs off the main thread.
    pub fn read_image_from(images_dir: &Path, name: &str) -> Option<Vec<u8>> {
        let name = safe_file_name(name)?;
        fs::read(images_dir.join(name)).ok()
    }

    /// Write every note as a Markdown file into a fresh, timestamped export folder.
    pub fn export_markdown(&self, files: &[(String, String, String)]) -> std::io::Result<PathBuf> {
        let root = self.dir.join("Exports").join(format!("FloatNotes-{}", ymd_hms(unix_secs())));
        fs::create_dir_all(&root)?;
        let mut used = std::collections::HashSet::new();
        for (folder, title, content) in files {
            let folder = sanitize_component(folder, "Notes");
            let dir = root.join(&folder);
            fs::create_dir_all(&dir)?;
            let base = sanitize_component(title, "Untitled");
            let mut candidate = format!("{folder}/{base}.md");
            let mut n = 2;
            while !used.insert(candidate.clone()) {
                candidate = format!("{folder}/{base} {n}.md");
                n += 1;
            }
            fs::write(root.join(&candidate), content)?;
        }
        Ok(root)
    }
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// Store an image fetched by sync (worker thread).
pub fn write_image_to(images_dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let name = safe_file_name(name).ok_or_else(|| std::io::Error::other("bad image name"))?;
    write_atomic(&images_dir.join(name), bytes)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp~");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

/// Accept only plain file names (no separators, no leading dot).
/// A theme file name: "<name>.sntheme", no path, not hidden.
fn is_theme_name(name: &str) -> bool {
    name.len() > ".sntheme".len()
        && name.len() <= 160
        && name.ends_with(".sntheme")
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

/// A theme's JSON (the web UI interprets it; see ui/js/theme.js).
pub fn parse_theme(content: &str) -> Result<Value, String> {
    if content.len() > 1 << 20 {
        return Err("the file is larger than 1 MB".into());
    }
    let value: Value = serde_json::from_str(content).map_err(|e| e.to_string())?;
    if !value.is_object() {
        return Err("not a JSON object".into());
    }
    Ok(value)
}

fn safe_file_name(name: &str) -> Option<String> {
    let ok = !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    ok.then(|| name.to_string())
}

fn sanitize_component(s: &str, fallback: &str) -> String {
    let cleaned: String =
        s.chars().map(|c| if matches!(c, '/' | ':' | '\\' | '\0') || c.is_control() { '-' } else { c }).collect();
    let cleaned = cleaned.trim().trim_start_matches('.').trim();
    let cleaned: String = cleaned.chars().take(80).collect();
    if cleaned.is_empty() { fallback.to_string() } else { cleaned }
}

pub fn unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Days since 1970-01-01 -> (year, month, day). Howard Hinnant's civil_from_days.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// (year, month, day) -> days since 1970-01-01. Inverse of `civil`.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn ymd(secs: u64) -> String {
    let (y, m, d) = civil((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// ("YYYYMMDD", "YYYYMMDDTHHMMSSZ") in UTC, as SigV4 wants them.
pub fn amz_dates(secs: u64) -> (String, String) {
    let (y, m, d) = civil((secs / 86_400) as i64);
    let rem = secs % 86_400;
    let date = format!("{y:04}{m:02}{d:02}");
    let stamp = format!("{date}T{:02}{:02}{:02}Z", rem / 3600, (rem % 3600) / 60, rem % 60);
    (date, stamp)
}

fn ymd_hms(secs: u64) -> String {
    let rem = secs % 86_400;
    format!("{}-{:02}{:02}{:02}", ymd(secs), rem / 3600, (rem % 3600) / 60, rem % 60)
}

// ---------------------------------------------------------------------------
// Launch at login (a per-user LaunchAgent; works for both the bare binary and the .app bundle)
// ---------------------------------------------------------------------------

fn launch_agent_path() -> PathBuf {
    home().join("Library/LaunchAgents").join(format!("{LAUNCH_AGENT_LABEL}.plist"))
}

pub fn launch_at_login_enabled() -> bool {
    launch_agent_path().exists()
}

pub fn set_launch_at_login(enable: bool) -> std::io::Result<()> {
    let path = launch_agent_path();
    if !enable {
        if path.exists() {
            fs::remove_file(path)?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>--hidden</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#,
        label = LAUNCH_AGENT_LABEL,
        exe = xml_escape(&exe.to_string_lossy()),
    );
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, plist)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_723), (2024, 1, 1));
        assert_eq!(civil(20_797), (2026, 12, 10));
    }

    #[test]
    fn file_names() {
        assert!(safe_file_name("abc-12_3.png").is_some());
        assert!(safe_file_name("../x.png").is_none());
        assert!(safe_file_name("a/b.png").is_none());
        assert!(safe_file_name(".hidden").is_none());
    }

    #[test]
    fn settings_sanitize() {
        let s = Settings { width: 10_000.0, side: "up".into(), theme: "x".into(), ..Default::default() }.sanitized();
        assert_eq!(s.width, Settings::MAX_WIDTH);
        assert_eq!(s.side, "right");
        assert_eq!(s.theme, "dark");
        assert_eq!(Settings { opacity: 0.0, ..Default::default() }.sanitized().opacity, Settings::MIN_OPACITY);
        assert_eq!(Settings { opacity: f64::NAN, ..Default::default() }.sanitized().opacity, 1.0);
        let parsed: Settings = serde_json::from_str(r#"{"side":"left"}"#).unwrap();
        assert!(parsed.left());
        assert!(parsed.edge_swipe);
        // Replaces revealOnHover; an old "off" stays off.
        let old: Settings = serde_json::from_str(r#"{"revealOnHover":false}"#).unwrap();
        assert!(!old.edge_swipe);
        // Settings files from before i18n / sync existed get the new defaults.
        let old: Settings = serde_json::from_str(r#"{"theme":"light","width":300}"#).unwrap();
        let old = old.sanitized();
        assert_eq!(old.language, "zh-TW");
        assert_eq!(old.editor_mode, "rich");
        assert!(!old.sync.enabled && old.sync.path_style);
        let s = Settings { language: "fr".into(), ..Default::default() }.sanitized();
        assert_eq!(s.language, "zh-TW");
    }

    #[test]
    fn themes() {
        let dir = std::env::temp_dir().join(format!("floatnotes-themes-{}", std::process::id()));
        let storage = Storage { dir: dir.clone() };
        assert!(storage.list_themes().is_empty());
        assert_eq!(storage.install_theme("Fresh.sntheme", r#"{"any":{}}"#).unwrap(), "Fresh.sntheme");
        // Paths are dropped, the extension is forced, hidden names are refused.
        assert_eq!(storage.install_theme("../../evil.json", "{}").unwrap(), "evil.sntheme");
        assert_eq!(storage.install_theme(".sntheme", "{}").unwrap(), "Theme.sntheme");
        assert!(storage.install_theme("Bad.sntheme", "{not json").is_err());
        assert!(storage.install_theme("List.sntheme", "[1, 2]").is_err());
        assert_eq!(storage.list_themes(), ["evil.sntheme", "Fresh.sntheme", "Theme.sntheme"]);
        assert!(storage.theme_path("../x.sntheme").is_none() && storage.theme_path("x.json").is_none());
        let s = Settings { color_theme: "../x.sntheme".into(), ..Default::default() }.sanitized();
        assert_eq!(s.color_theme, "");
        let s = Settings { color_theme: "Fresh.sntheme".into(), ..Default::default() }.sanitized();
        assert_eq!(s.color_theme, "Fresh.sntheme");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn civil_round_trip() {
        for days in [-1000, 0, 19_723, 20_797, 60_000] {
            let (y, m, d) = civil(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
    }

    #[test]
    fn amz_date_format() {
        assert_eq!(amz_dates(1_369_353_600), ("20130524".to_string(), "20130524T000000Z".to_string()));
        assert_eq!(amz_dates(1_796_911_933).1, "20261210T141213Z");
    }
}
