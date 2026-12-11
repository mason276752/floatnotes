//! Sync with any S3-compatible object store (AWS S3, Cloudflare R2, Backblaze
//! B2, MinIO, Wasabi, …) or a git repository (`git`) — one at a time.
//!
//! The bucket (or the repository's notes folder) holds plain Markdown files
//! people can read and edit (see `layout`), plus a small manifest. One sync
//! round:
//!
//! 1. `fetch` — list the prefix, read the manifest, and rebuild the notes
//!    document from the `.md` files (unchanged files come from a local cache,
//!    files edited outside FloatNotes win, new `.md` files are imported).
//! 2. The UI merges that with the local notes (ui/js/sync.js).
//! 3. `push` — write the files whose content changed (each with `If-Match` on
//!    the ETag we listed), then the manifest (`If-Match` on the one we read),
//!    then delete files that were renamed or removed. Any precondition failure
//!    means another device wrote meanwhile: the caller starts over from 1.
//!
//! The secret access key never touches settings.json: it lives in its own
//! owner-only file, sync-secret.json, in the data folder (or comes from
//! `FLOATNOTES_S3_SECRET`, for testing). Older versions kept it in the macOS
//! Keychain; it is moved out of there once.

mod git;
mod layout;
mod s3;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use s3::{Listed, Object, Precondition, sha256_hex};

// ---------------------------------------------------------------------------
// Where to sync
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Target {
    S3(s3::Target),
    Git(git::Target),
}

impl Target {
    /// `data_dir` is the app's own folder (a git notes folder must stay out of it).
    pub fn from_settings(
        s: &storage::SyncSettings,
        secret: Option<String>,
        data_dir: &Path,
    ) -> Result<Target, SyncError> {
        match s.provider.as_str() {
            "git" => git::Target::from_settings(s, data_dir).map(Target::Git),
            _ => s3::Target::from_settings(s, secret).map(Target::S3),
        }
    }

    pub fn id(&self) -> String {
        match self {
            Target::S3(t) => t.id(),
            Target::Git(t) => t.id(),
        }
    }
}

/// The store `fetch` and `push` talk to: objects in a bucket, or files in a
/// git working tree (bracketed by `begin` / `finish`).
pub enum Client {
    S3(s3::Client),
    Git(git::Client),
}

impl Client {
    pub fn new(target: Target) -> Client {
        match target {
            Target::S3(t) => Client::S3(s3::Client::new(t)),
            Target::Git(t) => Client::Git(git::Client::new(t)),
        }
    }

    fn list(&self) -> Result<HashMap<String, Listed>, SyncError> {
        match self {
            Client::S3(c) => c.list(),
            Client::Git(c) => c.list(),
        }
    }

    fn get(&self, name: &str) -> Result<Option<Object>, SyncError> {
        match self {
            Client::S3(c) => c.get(name),
            Client::Git(c) => c.get(name),
        }
    }

    fn put(
        &self,
        name: &str,
        body: &[u8],
        content_type: &str,
        cond: &Precondition,
        hash: Option<&str>,
    ) -> Result<Option<String>, SyncError> {
        match self {
            Client::S3(c) => c.put(name, body, content_type, cond, hash),
            Client::Git(c) => c.put(name, body, content_type, cond, hash),
        }
    }

    fn delete(&self, name: &str) -> Result<(), SyncError> {
        match self {
            Client::S3(c) => c.delete(name),
            Client::Git(c) => c.delete(name),
        }
    }

    /// Before reading: git brings the folder up to date.
    fn begin(&self) -> Result<(), SyncError> {
        match self {
            Client::S3(_) => Ok(()),
            Client::Git(c) => c.begin(),
        }
    }

    /// After writing: git commits and pushes.
    fn finish(&self) -> Result<(), SyncError> {
        match self {
            Client::S3(_) => Ok(()),
            Client::Git(c) => c.finish(),
        }
    }
}

use crate::storage;

/// Where older versions kept the secret.
const KEYCHAIN_SERVICE: &str = "app.floatnotes.s3";
const KEYCHAIN_ACCOUNT: &str = "secret-access-key";
pub const SECRET_FILE: &str = "sync-secret.json";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum SyncError {
    /// Something in the bucket changed between our read and our write.
    Conflict,
    /// Settings are incomplete or malformed; the detail names the field.
    Config(String),
    NoSecret,
    Auth(String),
    Http(u16, String),
    Network(String),
    RemoteCorrupt(String),
    /// Something on this Mac (disk write, UI not answering).
    Local(String),
}

impl SyncError {
    /// Stable code the UI translates.
    pub fn code(&self) -> &'static str {
        match self {
            SyncError::Conflict => "conflict",
            SyncError::Config(_) => "config",
            SyncError::NoSecret => "noSecret",
            SyncError::Auth(_) => "auth",
            SyncError::Http(..) => "http",
            SyncError::Network(_) => "network",
            SyncError::RemoteCorrupt(_) => "remoteCorrupt",
            SyncError::Local(_) => "local",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            SyncError::Conflict | SyncError::NoSecret => String::new(),
            SyncError::Config(s)
            | SyncError::Auth(s)
            | SyncError::Network(s)
            | SyncError::RemoteCorrupt(s)
            | SyncError::Local(s) => s.clone(),
            SyncError::Http(code, msg) => format!("HTTP {code} {msg}").trim().to_string(),
        }
    }
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code(), self.detail())
    }
}

// ---------------------------------------------------------------------------
// Secret storage
// ---------------------------------------------------------------------------

/// The saved secret access key (`dir` is the data folder).
pub fn load_secret(dir: &Path) -> Option<String> {
    if let Ok(s) = std::env::var("FLOATNOTES_S3_SECRET") {
        return Some(s);
    }
    let value: Value = serde_json::from_slice(&fs::read(dir.join(SECRET_FILE)).ok()?).ok()?;
    value["secretAccessKey"].as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// Save (or, when empty, forget) the secret access key, readable only by this user.
pub fn store_secret(dir: &Path, secret: &str) -> Result<(), String> {
    if std::env::var("FLOATNOTES_S3_SECRET").is_ok() {
        return Ok(()); // test override: leave the real file alone
    }
    let path = dir.join(SECRET_FILE);
    if secret.is_empty() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let tmp = path.with_extension("tmp~");
    let bytes = serde_json::to_vec_pretty(&json!({ "secretAccessKey": secret })).map_err(|e| e.to_string())?;
    let write = || -> std::io::Result<()> {
        let _ = fs::remove_file(&tmp);
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, &path)
    };
    write().map_err(|e| e.to_string())
}

/// Move a secret saved by an older version from the Keychain into the file;
/// the Keychain entry is deleted once the file is written.
pub fn migrate_keychain_secret(dir: &Path) -> Option<String> {
    if std::env::var("FLOATNOTES_S3_SECRET").is_ok() {
        return None;
    }
    let secret = security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .filter(|s| !s.is_empty())?;
    if store_secret(dir, &secret).is_ok() {
        let _ = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT);
    }
    Some(secret)
}

// ---------------------------------------------------------------------------
// Local state
// ---------------------------------------------------------------------------

/// sync-state.json
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    /// Which remote this state belongs to (see `Target::id`).
    pub target: String,
    pub last_sync: Option<u64>,
    /// Images already uploaded (they never change once named).
    pub uploaded: Vec<String>,
}

/// sync-cache.json: the note files we last read or wrote, so unchanged notes
/// aren't downloaded again on every sync.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Cache {
    pub files: HashMap<String, Cached>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Cached {
    pub etag: String,
    pub hash: String,
    pub text: String,
}

// ---------------------------------------------------------------------------
// Fetch
// ---------------------------------------------------------------------------

/// What `fetch` found; handed back to `push` after the UI has merged.
pub struct Remote {
    /// The bucket's notes in the app's document shape (None: nothing there yet).
    pub doc: Option<Value>,
    manifest: Option<Value>,
    manifest_etag: Option<String>,
    listing: HashMap<String, Listed>,
    /// The bucket needs rewriting even if nothing changed here (outside edits,
    /// imported files, missing files, old single-file format).
    dirty: bool,
    /// Files imported from outside FloatNotes; removed if the note gets another name.
    imported: Vec<String>,
    legacy: bool,
}

enum Resolved {
    Text(String, Option<u64>),
    Missing,
}

/// Text of a note file at the version the manifest describes (or an outside edit of it).
fn resolve(
    client: &Client,
    cache: &mut Cache,
    listing: &HashMap<String, Listed>,
    file: &str,
    hash: &str,
) -> Result<Resolved, SyncError> {
    let listed = listing.get(file);
    if let Some(c) = cache.files.get(file)
        && c.hash == hash
        && listed.is_none_or(|l| l.etag == c.etag)
    {
        return Ok(Resolved::Text(c.text.clone(), None));
    }
    let cached_version = |cache: &Cache| match cache.files.get(file) {
        Some(c) if c.hash == hash => Resolved::Text(c.text.clone(), None),
        _ => Resolved::Missing,
    };
    let Some(listed) = listed else { return Ok(cached_version(cache)) };
    let Some(obj) = client.get(file)? else { return Ok(cached_version(cache)) };
    let got = sha256_hex(&obj.body);
    let etag = obj.etag.clone().unwrap_or_else(|| listed.etag.clone());
    let text = layout::from_file(&String::from_utf8_lossy(&obj.body));
    if got == hash {
        cache.files.insert(file.to_string(), Cached { etag, hash: got, text: text.clone() });
        Ok(Resolved::Text(text, None))
    } else if obj.meta_hash.is_some() {
        // Written by FloatNotes elsewhere but not in the manifest (yet): another
        // device is mid-sync, or gave up. Stick to the manifest's version.
        Ok(cached_version(cache))
    } else {
        // Edited outside FloatNotes (S3 console, another app): that edit wins.
        cache.files.insert(file.to_string(), Cached { etag, hash: got, text: text.clone() });
        Ok(Resolved::Text(text, Some(listed.modified_ms)))
    }
}

/// `.md` files under notes/ that FloatNotes doesn't know about become notes.
fn import_untracked(
    client: &Client,
    cache: &Cache,
    doc: &mut Value,
    remote: &mut Remote,
    tracked: &HashSet<String>,
) -> Result<(), SyncError> {
    let mut candidates: Vec<(&String, &Listed)> = remote
        .listing
        .iter()
        .filter(|(name, _)| name.starts_with("notes/") && name.ends_with(".md"))
        .filter(|(name, _)| !tracked.contains(*name) && !cache.files.contains_key(*name))
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(b.0));
    let mut imported = Vec::new();
    for (name, listed) in candidates {
        let Some(obj) = client.get(name)? else { continue };
        if obj.meta_hash.is_some() {
            continue; // another device's write in progress
        }
        let text = layout::from_file(&String::from_utf8_lossy(&obj.body));
        let mut known = false;
        layout::for_each_note(doc, |n| known |= n["text"].as_str() == Some(text.as_str()));
        if text.trim().is_empty() || known {
            continue;
        }
        let dir = name["notes/".len()..].rsplit_once('/').map_or("", |(d, _)| d).to_string();
        let folder_name = if dir.is_empty() { "Notes".to_string() } else { dir };
        let ms = listed.modified_ms;
        let folders = doc["folders"].as_array_mut().expect("document has folders");
        let fi = match folders.iter().position(|f| {
            layout::sanitize(f["name"].as_str().unwrap_or(""), "Notes").to_lowercase() == folder_name.to_lowercase()
        }) {
            Some(i) => i,
            None => {
                folders.push(json!({
                    "id": format!("ext-{}", &sha256_hex(folder_name.as_bytes())[..12]),
                    "name": folder_name, "color": "", "created": ms, "updated": ms, "notes": [],
                }));
                folders.len() - 1
            }
        };
        if let Some(notes) = folders[fi]["notes"].as_array_mut() {
            notes.push(json!({
                "id": format!("ext-{}", &sha256_hex(name.as_bytes())[..12]),
                "text": text, "color": "", "created": ms, "updated": ms,
            }));
        }
        imported.push(name.clone());
    }
    if !imported.is_empty() {
        remote.dirty = true;
        remote.imported = imported;
    }
    Ok(())
}

pub fn fetch(client: &Client, cache: &mut Cache) -> Result<Remote, SyncError> {
    client.begin()?;
    let listing = client.list()?;
    let mut remote = Remote {
        doc: None,
        manifest: None,
        manifest_etag: None,
        listing,
        dirty: false,
        imported: vec![],
        legacy: false,
    };
    let corrupt = |e: serde_json::Error| SyncError::RemoteCorrupt(e.to_string());

    let manifest_obj = if remote.listing.contains_key(layout::MANIFEST) { client.get(layout::MANIFEST)? } else { None };
    let Some(obj) = manifest_obj else {
        // Nothing in the new layout yet: an old single-file bucket, plain .md files, or nothing.
        let mut doc = match remote.listing.contains_key(layout::LEGACY) {
            true => match client.get(layout::LEGACY)? {
                Some(o) => {
                    remote.legacy = true;
                    remote.dirty = true;
                    Some(serde_json::from_slice::<Value>(&o.body).map_err(corrupt)?)
                }
                None => None,
            },
            false => None,
        };
        let mut skeleton = json!({ "version": 1, "modified": 0, "folders": [], "trash": [], "tombstones": {} });
        let target = doc.as_mut().unwrap_or(&mut skeleton);
        if !target["folders"].is_array() {
            target["folders"] = json!([]);
        }
        import_untracked(client, cache, target, &mut remote, &HashSet::new())?;
        if doc.is_none() && !remote.imported.is_empty() {
            doc = Some(skeleton);
        }
        remote.doc = doc;
        return Ok(remote);
    };

    remote.manifest_etag = obj.etag;
    let manifest: Value = serde_json::from_slice(&obj.body).map_err(corrupt)?;
    let mut doc = manifest.clone();
    let mut tracked = HashSet::new();
    let mut missing: HashSet<String> = HashSet::new();
    for slot in layout::note_slots(&doc) {
        let note = layout::note_at(&mut doc, slot);
        let file = note["file"].as_str().unwrap_or("").to_string();
        let hash = note["hash"].as_str().unwrap_or("").to_string();
        tracked.insert(file.clone());
        match resolve(client, cache, &remote.listing, &file, &hash)? {
            Resolved::Text(text, outside_edit) => {
                if let Some(ms) = outside_edit {
                    let updated = note["updated"].as_u64().unwrap_or(0);
                    note["updated"] = json!(ms.max(updated + 1));
                    remote.dirty = true;
                }
                note["text"] = json!(text);
            }
            Resolved::Missing => {
                missing.insert(note["id"].as_str().unwrap_or("").to_string());
                remote.dirty = true;
            }
        }
        if let Some(n) = note.as_object_mut() {
            n.remove("file");
            n.remove("hash");
        }
    }
    // Notes whose file is gone simply don't take part; the local copy wins and is re-uploaded.
    if !missing.is_empty() {
        if let Some(folders) = doc["folders"].as_array_mut() {
            for f in folders {
                if let Some(notes) = f["notes"].as_array_mut() {
                    notes.retain(|n| !missing.contains(n["id"].as_str().unwrap_or("")));
                }
            }
        }
        if let Some(trash) = doc["trash"].as_array_mut() {
            trash.retain(|t| !missing.contains(t["note"]["id"].as_str().unwrap_or("")));
        }
    }
    import_untracked(client, cache, &mut doc, &mut remote, &tracked)?;
    if let Some(d) = doc.as_object_mut() {
        d.remove("format");
    }
    remote.manifest = Some(manifest);
    remote.doc = Some(doc);
    Ok(remote)
}

/// Does the bucket already hold notes (new or old format)? For "Test connection".
pub fn probe(client: &Client) -> Result<bool, SyncError> {
    if let Client::Git(c) = client {
        return c.probe();
    }
    let listing = client.list()?;
    Ok(listing.contains_key(layout::MANIFEST)
        || listing.contains_key(layout::LEGACY)
        || listing.keys().any(|k| k.starts_with("notes/") && k.ends_with(".md")))
}

// ---------------------------------------------------------------------------
// Push
// ---------------------------------------------------------------------------

pub struct Pushed {
    pub uploaded: Vec<String>,
    pub downloaded: Vec<String>,
}

pub fn push(
    client: &Client,
    merged: &Value,
    remote: &Remote,
    cache: &mut Cache,
    images_dir: &Path,
    uploaded_images: &HashSet<String>,
) -> Result<Pushed, SyncError> {
    let previous = remote.manifest.as_ref().map(layout::files_by_id).unwrap_or_default();
    let (manifest, files) = layout::build(merged, &previous);

    // 1. Note files whose content changed.
    for f in &files {
        let listed = remote.listing.get(&f.name);
        let unchanged =
            listed.is_some_and(|l| cache.files.get(&f.name).is_some_and(|c| c.etag == l.etag && c.hash == f.hash));
        if unchanged {
            continue;
        }
        let cond = match listed {
            Some(l) => Precondition::IfMatch(l.etag.clone()),
            None => Precondition::IfNoneMatch,
        };
        let etag = client.put(&f.name, &f.bytes, "text/markdown; charset=utf-8", &cond, Some(&f.hash))?;
        cache.files.insert(
            f.name.clone(),
            Cached { etag: etag.unwrap_or_default(), hash: f.hash.clone(), text: f.text.clone() },
        );
    }

    // 2. The manifest: the moment the new state becomes visible to other devices.
    if remote.dirty || remote.manifest.as_ref() != Some(&manifest) {
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| SyncError::Local(e.to_string()))?;
        let cond = match &remote.manifest_etag {
            Some(e) => Precondition::IfMatch(e.clone()),
            None => Precondition::IfNoneMatch,
        };
        client.put(layout::MANIFEST, &bytes, "application/json", &cond, None)?;
    }

    // 3. Tidy up (best effort): renamed or removed notes, renamed imports, the old single file.
    let current: HashSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
    let mut stale: Vec<String> =
        previous.values().chain(remote.imported.iter()).filter(|n| !current.contains(n.as_str())).cloned().collect();
    if remote.legacy {
        stale.push(layout::LEGACY.to_string());
    }
    stale.sort();
    stale.dedup();
    for name in stale {
        if remote.listing.contains_key(&name) && client.delete(&name).is_ok() {
            cache.files.remove(&name);
        }
    }
    cache.files.retain(|name, _| current.contains(name.as_str()));
    if !remote.listing.contains_key(layout::README) {
        let _ = client.put(
            layout::README,
            layout::README_TEXT.as_bytes(),
            "text/markdown; charset=utf-8",
            &Precondition::None,
            None,
        );
    }

    // 4. Images.
    let mut uploaded = Vec::new();
    let mut downloaded = Vec::new();
    for name in referenced_images(merged) {
        let key = format!("images/{name}");
        let local = images_dir.join(&name);
        if local.exists() {
            if !uploaded_images.contains(&name) && !remote.listing.contains_key(&key) {
                let bytes = std::fs::read(&local).map_err(|e| SyncError::Local(e.to_string()))?;
                client.put(&key, &bytes, mime_for_image(&name), &Precondition::None, None)?;
            }
            if !uploaded_images.contains(&name) {
                uploaded.push(name);
            }
        } else if let Some(obj) = client.get(&key)?
            && storage::write_image_to(images_dir, &name, &obj.body).is_ok()
        {
            downloaded.push(name);
        }
    }
    client.finish()?;
    Ok(Pushed { uploaded, downloaded })
}

fn mime_for_image(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
}

/// Every `img/<name>` referenced from any string in the document.
pub fn referenced_images(doc: &Value) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                let mut rest = s.as_str();
                while let Some(i) = rest.find("img/") {
                    let tail = &rest[i + 4..];
                    let end = tail
                        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
                        .unwrap_or(tail.len());
                    let name = tail[..end].trim_end_matches('.');
                    if !name.is_empty() && !name.starts_with('.') && !out.iter().any(|n| n == name) {
                        out.push(name.to_string());
                    }
                    rest = &tail[end..];
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(doc, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git").args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn note_texts(doc: &Value) -> Vec<String> {
        let mut out = Vec::new();
        layout::for_each_note(&mut doc.clone(), |n| out.push(n["text"].as_str().unwrap_or("").to_string()));
        out.sort();
        out
    }

    /// Two devices syncing through a bare repository.
    #[test]
    fn git_round_trip() {
        let root = std::env::temp_dir().join(format!("floatnotes-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (bare, data, images) = (root.join("remote.git"), root.join("data"), root.join("images"));
        for d in [&bare, &data, &images] {
            fs::create_dir_all(d).unwrap();
        }
        git(&bare, &["init", "--quiet", "--bare", "-b", "main"]);
        let device = |name: &str| {
            let s = storage::SyncSettings {
                enabled: true,
                provider: "git".into(),
                git_dir: root.join(name).to_string_lossy().into_owned(),
                git_remote: bare.to_string_lossy().into_owned(),
                git_branch: "main".into(),
                ..Default::default()
            };
            Client::new(Target::from_settings(&s, None, &data).unwrap())
        };
        let (a, b) = (device("a"), device("b"));
        let (mut cache_a, mut cache_b) = (Cache::default(), Cache::default());
        let none = HashSet::new();
        let doc = |text: &str, updated: u64| {
            json!({ "version": 1, "modified": updated, "trash": [], "tombstones": {}, "folders": [{
                "id": "f1", "name": "Inbox", "color": "", "created": 1, "updated": 1,
                "notes": [{ "id": "n1", "text": text, "color": "yellow", "created": 1, "updated": updated }] }] })
        };

        // A starts on an empty remote and pushes its note.
        let remote_a = fetch(&a, &mut cache_a).unwrap();
        assert!(remote_a.doc.is_none());
        push(&a, &doc("# Hello\nfrom A", 10), &remote_a, &mut cache_a, &images, &none).unwrap();
        let files = git(&bare, &["ls-tree", "-r", "--name-only", "main"]);
        assert!(files.contains("manifest.json") && files.contains("notes/Inbox/Hello.md"), "{files}");

        // B (a fresh folder) gets it, edits it, pushes.
        let remote_b = fetch(&b, &mut cache_b).unwrap();
        assert_eq!(note_texts(remote_b.doc.as_ref().unwrap()), ["# Hello\nfrom A"]);
        push(&b, &doc("# Hello\nedited on B", 20), &remote_b, &mut cache_b, &images, &none).unwrap();

        // A pushing on top of what it fetched earlier is rejected: fetch and merge again.
        let stale = push(&a, &doc("# Hello\nstale A", 15), &remote_a, &mut cache_a, &images, &none);
        assert!(matches!(stale, Err(SyncError::Conflict)), "expected a conflict");
        let remote_a = fetch(&a, &mut cache_a).unwrap();
        assert_eq!(note_texts(remote_a.doc.as_ref().unwrap()), ["# Hello\nedited on B"]);

        // A file edited by hand in A's folder (not committed) wins over the remote.
        fs::write(root.join("a/notes/Inbox/Hello.md"), "# Hello\nhand edit\n").unwrap();
        fs::write(root.join("a/other.txt"), "not ours").unwrap();
        let remote_a = fetch(&a, &mut cache_a).unwrap();
        assert_eq!(note_texts(remote_a.doc.as_ref().unwrap()), ["# Hello\nhand edit"]);
        let merged = remote_a.doc.clone().unwrap();
        push(&a, &merged, &remote_a, &mut cache_a, &images, &none).unwrap();
        let remote_b = fetch(&b, &mut cache_b).unwrap();
        assert_eq!(note_texts(remote_b.doc.as_ref().unwrap()), ["# Hello\nhand edit"]);
        // Files that aren't FloatNotes' are neither committed nor removed.
        assert!(!git(&bare, &["ls-tree", "-r", "--name-only", "main"]).contains("other.txt"));
        assert!(root.join("a/other.txt").exists());

        // Test connection.
        assert!(probe(&a).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn secret_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("floatnotes-secret-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(load_secret(&dir), None);
        store_secret(&dir, "abc/123").unwrap();
        assert_eq!(load_secret(&dir).as_deref(), Some("abc/123"));
        let mode = fs::metadata(dir.join(SECRET_FILE)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "only the owner may read it");
        store_secret(&dir, "replaced").unwrap();
        assert_eq!(load_secret(&dir).as_deref(), Some("replaced"));
        store_secret(&dir, "").unwrap();
        assert_eq!(load_secret(&dir), None);
        store_secret(&dir, "").unwrap(); // forgetting twice is fine
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_image_references() {
        let doc = json!({"folders":[{"notes":[{"text":"a ![](img/x-1.png) b img/y.jpg."}]}]});
        assert_eq!(referenced_images(&doc), vec!["x-1.png", "y.jpg"]);
    }
}
