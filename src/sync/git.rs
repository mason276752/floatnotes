//! Sync through a git repository, using the system's `git` and whatever
//! credentials it already has (SSH keys, a credential helper).
//!
//! The notes folder is a working tree holding the same readable layout as an
//! S3 bucket (see `layout`): manifest.json, README.md, notes/**.md, images/**.
//! FloatNotes only ever reads, writes and commits those; anything else in the
//! repository is left alone. One sync round:
//!
//! - `begin`: set the repository up if needed, keep `.md` files edited outside
//!   FloatNotes, then bring our files to exactly what the remote branch has.
//! - list / get / put / delete work on the files (`fetch` and `push` in mod.rs
//!   are the same as for S3).
//! - `finish`: commit our files and push. A rejected push (someone else pushed
//!   first) is a `Conflict`, so the caller fetches, merges and tries again.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::UNIX_EPOCH;

use super::SyncError;
use super::s3::{Listed, Object, Precondition, sha256_hex};
use crate::storage::SyncSettings;

/// Top-level names FloatNotes owns in the folder.
const OWNED: [&str; 5] = ["manifest.json", "README.md", "notes.json", "notes", "images"];
const OWNED_DIRS: [&str; 2] = ["notes", "images"];

#[derive(Clone, Debug)]
pub struct Target {
    dir: PathBuf,
    remote: String,
    branch: String,
}

fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(rest),
        None if p == "~" => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()),
        None => PathBuf::from(p),
    }
}

/// Is `inner` the same folder as `outer`, or inside it?
fn within(inner: &Path, outer: &Path) -> bool {
    // The notes folder may not exist yet: resolve its closest existing ancestor.
    let mut probe = inner.to_path_buf();
    let mut tail = Vec::new();
    while !probe.exists() {
        let Some(name) = probe.file_name().map(|n| n.to_os_string()) else { break };
        tail.push(name);
        if !probe.pop() {
            break;
        }
    }
    let mut resolved = probe.canonicalize().unwrap_or(probe);
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    resolved.starts_with(outer.canonicalize().unwrap_or_else(|_| outer.to_path_buf()))
}

pub fn valid_branch(b: &str) -> bool {
    !b.is_empty()
        && b.len() <= 100
        && !b.starts_with(['-', '/', '.'])
        && !b.ends_with(['/', '.'])
        && !b.contains("..")
        && !b.contains("//")
        && !b.ends_with(".lock")
        && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
}

impl Target {
    /// `data_dir`: the app's own folder, which must not be (inside) the notes
    /// folder's repository contents — settings and the S3 secret live there.
    pub fn from_settings(s: &SyncSettings, data_dir: &Path) -> Result<Target, SyncError> {
        let dir = expand_home(s.git_dir.trim());
        if s.git_dir.trim().is_empty() || !dir.is_absolute() {
            return Err(SyncError::Config("gitDir".into()));
        }
        if within(&dir, data_dir) || within(data_dir, &dir) {
            return Err(SyncError::Config("gitDir".into()));
        }
        let branch = if s.git_branch.trim().is_empty() { "main".to_string() } else { s.git_branch.trim().to_string() };
        if !valid_branch(&branch) {
            return Err(SyncError::Config("gitBranch".into()));
        }
        let remote = s.git_remote.trim().to_string();
        if remote.starts_with('-') || remote.chars().any(|c| c.is_control() || c == ' ') {
            return Err(SyncError::Config("gitRemote".into()));
        }
        Ok(Target { dir, remote, branch })
    }

    pub fn id(&self) -> String {
        format!("git|{}|{}|{}", self.dir.display(), self.remote, self.branch)
    }
}

pub struct Client {
    t: Target,
    git: PathBuf,
}

/// The git to run: Homebrew's if installed, else the system one.
fn find_git() -> PathBuf {
    ["/opt/homebrew/bin/git", "/usr/local/bin/git", "/usr/bin/git"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from("git"))
}

/// Turn git's complaint into an error the UI can explain.
fn git_error(out: &Output) -> SyncError {
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let detail = if stderr.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { stderr };
    let lower = detail.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if has(&["[rejected]", "non-fast-forward", "fetch first", "updates were rejected"]) {
        SyncError::Conflict
    } else if has(&[
        "could not resolve host",
        "unable to access",
        "timed out",
        "network is unreachable",
        "connection refused",
    ]) {
        SyncError::Network(detail)
    } else if has(&[
        "authentication failed",
        "permission denied",
        "could not read username",
        "could not read from remote",
        "repository not found",
        "access denied",
    ]) {
        SyncError::Auth(detail)
    } else {
        SyncError::Local(detail.lines().take(3).collect::<Vec<_>>().join(" "))
    }
}

impl Client {
    pub fn new(t: Target) -> Client {
        Client { t, git: find_git() }
    }

    fn command(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.git);
        // Never wait for a password prompt, run someone's hooks, or ask GPG for a passphrase.
        cmd.args(["-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false", "-c", "core.quotepath=false"])
            .args(["-c", "http.lowSpeedLimit=1000", "-c", "http.lowSpeedTime=30"])
            .args(args)
            .current_dir(cwd)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .env("LANG", "C");
        if std::env::var_os("GIT_SSH_COMMAND").is_none() {
            cmd.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=15");
        }
        let path = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", format!("/opt/homebrew/bin:/usr/local/bin:{path}"));
        cmd
    }

    fn run(&self, args: &[&str]) -> Result<Output, SyncError> {
        self.command(&self.t.dir, args).output().map_err(|_| SyncError::Config("git".into()))
    }

    /// Run git in the notes folder; stdout on success.
    fn ok(&self, args: &[&str]) -> Result<String, SyncError> {
        let out = self.run(args)?;
        if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(git_error(&out)) }
    }

    fn check_git(&self) -> Result<(), SyncError> {
        if self.git == Path::new("/usr/bin/git") {
            // Without the Command Line Tools this is a stub that offers to install them.
            let tools = Command::new("/usr/bin/xcode-select").arg("-p").output();
            if !tools.is_ok_and(|o| o.status.success()) {
                return Err(SyncError::Config("gitTools".into()));
            }
        }
        let out = Command::new(&self.git).arg("--version").output();
        match out {
            Ok(o) if o.status.success() => Ok(()),
            _ => Err(SyncError::Config("git".into())),
        }
    }

    fn remote_ref(&self) -> String {
        format!("refs/remotes/origin/{}", self.t.branch)
    }

    /// A path inside the folder that FloatNotes owns, from a layout name.
    fn path(&self, name: &str) -> Result<PathBuf, SyncError> {
        let parts: Vec<&str> = name.split('/').collect();
        let ok = !name.is_empty()
            && OWNED.contains(&parts[0])
            && parts.iter().all(|p| !p.is_empty() && *p != "." && *p != ".." && !p.starts_with('.'));
        if !ok {
            return Err(SyncError::Local(format!("refusing to touch {name:?}")));
        }
        Ok(self.t.dir.join(name))
    }

    /// Content hash for notes; size and time for images (they never change once named).
    fn etag(name: &str, meta: &fs::Metadata, body: Option<&[u8]>) -> String {
        match body {
            Some(b) if !name.starts_with("images/") => sha256_hex(b),
            _ => {
                let ms =
                    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
                format!("{}-{ms}", meta.len())
            }
        }
    }

    pub fn list(&self) -> Result<HashMap<String, Listed>, SyncError> {
        let mut out = HashMap::new();
        let mut stack: Vec<String> = OWNED.iter().map(|s| s.to_string()).collect();
        while let Some(name) = stack.pop() {
            let path = self.t.dir.join(&name);
            let Ok(meta) = fs::metadata(&path) else { continue };
            if meta.is_dir() {
                if !OWNED_DIRS.iter().any(|d| name == *d || name.starts_with(&format!("{d}/"))) {
                    continue;
                }
                for entry in fs::read_dir(&path).map_err(|e| SyncError::Local(e.to_string()))?.flatten() {
                    let file = entry.file_name().to_string_lossy().into_owned();
                    if !file.starts_with('.') {
                        stack.push(format!("{name}/{file}"));
                    }
                }
            } else if meta.is_file() {
                let body = if name.starts_with("images/") { None } else { fs::read(&path).ok() };
                let modified_ms = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as u64);
                out.insert(name.clone(), Listed { etag: Self::etag(&name, &meta, body.as_deref()), modified_ms });
            }
        }
        Ok(out)
    }

    pub fn get(&self, name: &str) -> Result<Option<Object>, SyncError> {
        let path = self.path(name)?;
        let Ok(body) = fs::read(&path) else { return Ok(None) };
        let meta = fs::metadata(&path).map_err(|e| SyncError::Local(e.to_string()))?;
        // No "written by FloatNotes" marker in git: a file that doesn't match the
        // manifest was edited outside FloatNotes (commits are all-or-nothing).
        Ok(Some(Object { etag: Some(Self::etag(name, &meta, Some(&body))), body, meta_hash: None }))
    }

    pub fn put(
        &self,
        name: &str,
        body: &[u8],
        _content_type: &str,
        _cond: &Precondition,
        _hash: Option<&str>,
    ) -> Result<Option<String>, SyncError> {
        let path = self.path(name)?;
        let local = |e: std::io::Error| SyncError::Local(e.to_string());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(local)?;
        }
        let tmp = path.with_extension("tmp~");
        fs::write(&tmp, body).map_err(local)?;
        fs::rename(&tmp, &path).map_err(local)?;
        let meta = fs::metadata(&path).map_err(local)?;
        Ok(Some(Self::etag(name, &meta, Some(body))))
    }

    pub fn delete(&self, name: &str) -> Result<(), SyncError> {
        let path = self.path(name)?;
        match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(SyncError::Local(e.to_string())),
            _ => {}
        }
        // Drop folders left empty under notes/ (git doesn't keep them anyway).
        let root = self.t.dir.join("notes");
        let mut dir = path.parent().map(Path::to_path_buf);
        while let Some(d) = dir {
            if d == root || !d.starts_with(&root) || fs::remove_dir(&d).is_err() {
                break;
            }
            dir = d.parent().map(Path::to_path_buf);
        }
        Ok(())
    }

    /// `.md` files under notes/ changed since the last commit: edits made
    /// outside FloatNotes, which must survive bringing the folder up to date.
    fn outside_edits(&self) -> Result<Vec<(String, Vec<u8>)>, SyncError> {
        let status = self.ok(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "notes"])?;
        let mut out = Vec::new();
        let mut entries = status.split('\0');
        while let Some(entry) = entries.next() {
            if entry.len() < 4 {
                continue;
            }
            let (code, name) = entry.split_at(3);
            if code.starts_with(['R', 'C']) {
                entries.next(); // the old name
            }
            if name.ends_with(".md")
                && let Ok(path) = self.path(name)
                && let Ok(body) = fs::read(&path)
            {
                out.push((name.to_string(), body));
            }
        }
        Ok(out)
    }

    fn ensure_repo(&self) -> Result<(), SyncError> {
        fs::create_dir_all(&self.t.dir).map_err(|_| SyncError::Config("gitDir".into()))?;
        if !self.t.dir.join(".git").exists() {
            self.ok(&["init", "--quiet", "-b", &self.t.branch])?;
        }
        if !self.t.remote.is_empty() {
            let current = self.run(&["remote", "get-url", "origin"])?;
            if !current.status.success() {
                self.ok(&["remote", "add", "origin", &self.t.remote])?;
            } else if String::from_utf8_lossy(&current.stdout).trim() != self.t.remote {
                self.ok(&["remote", "set-url", "origin", &self.t.remote])?;
            }
        }
        Ok(())
    }

    /// Bring FloatNotes' files to the remote branch's version (other files untouched).
    fn follow_remote(&self) -> Result<(), SyncError> {
        let b = &self.t.branch;
        let remote_ref = self.remote_ref();
        let heads = self.ok(&["ls-remote", "--heads", "origin", &format!("refs/heads/{b}")])?;
        if heads.trim().is_empty() {
            return Ok(()); // nothing pushed yet: our first push creates the branch
        }
        self.ok(&["fetch", "--quiet", "--no-tags", "origin", &format!("+refs/heads/{b}:{remote_ref}")])?;
        self.ok(&["symbolic-ref", "HEAD", &format!("refs/heads/{b}")])?;
        self.ok(&["reset", "--quiet", "--mixed", &remote_ref])?;
        let present = self.ok(&["ls-tree", "--name-only", &remote_ref, "--"])?;
        let ours: Vec<&str> = present.lines().filter(|n| OWNED.contains(n)).collect();
        if !ours.is_empty() {
            let mut args = vec!["checkout", remote_ref.as_str(), "--"];
            args.extend(&ours);
            self.ok(&args)?;
        }
        for name in OWNED {
            if !ours.contains(&name) && !OWNED_DIRS.contains(&name) {
                let _ = fs::remove_file(self.t.dir.join(name));
            }
        }
        let _ = self.run(&["clean", "-fdq", "--", "notes", "images"]);
        Ok(())
    }

    pub fn begin(&self) -> Result<(), SyncError> {
        self.check_git()?;
        self.ensure_repo()?;
        let saved = self.outside_edits()?;
        if !self.t.remote.is_empty() {
            self.follow_remote()?;
        }
        for (name, body) in saved {
            self.put(&name, &body, "", &Precondition::None, None)?;
        }
        Ok(())
    }

    pub fn finish(&self) -> Result<(), SyncError> {
        let mut paths = Vec::new();
        for name in OWNED {
            let tracked = self.ok(&["ls-files", "--", name]).is_ok_and(|s| !s.trim().is_empty());
            if tracked || self.t.dir.join(name).exists() {
                paths.push(name);
            }
        }
        if !paths.is_empty() {
            let mut args = vec!["add", "-A", "--"];
            args.extend(&paths);
            self.ok(&args)?;
        }
        let staged = !self.run(&["diff", "--cached", "--quiet"])?.status.success();
        if staged {
            let has_identity = self.run(&["config", "user.email"])?.status.success();
            let mut args: Vec<&str> = Vec::new();
            if !has_identity {
                args.extend(["-c", "user.name=FloatNotes", "-c", "user.email=floatnotes@localhost"]);
            }
            args.extend(["commit", "--quiet", "--no-verify", "-m", "FloatNotes sync"]);
            self.ok(&args)?;
        }
        if self.t.remote.is_empty() || !self.run(&["rev-parse", "--verify", "--quiet", "HEAD"])?.status.success() {
            return Ok(());
        }
        let ahead = match self.run(&["rev-list", "--count", &format!("{}..HEAD", self.remote_ref())])? {
            out if out.status.success() => String::from_utf8_lossy(&out.stdout).trim() != "0",
            _ => true, // the remote branch doesn't exist yet
        };
        if ahead {
            self.ok(&["push", "--quiet", "origin", &format!("HEAD:refs/heads/{}", self.t.branch)])?;
        }
        Ok(())
    }

    /// For "Test connection": is git usable and the remote reachable? Ok(true)
    /// when the branch (or, without a remote, the folder) already has notes.
    pub fn probe(&self) -> Result<bool, SyncError> {
        self.check_git()?;
        if self.t.remote.is_empty() {
            return Ok(self.t.dir.join("manifest.json").exists());
        }
        // Use the URL directly: the folder may not be set up yet.
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
        let out = self
            .command(&home, &["ls-remote", "--heads", &self.t.remote, &format!("refs/heads/{}", self.t.branch)])
            .output()
            .map_err(|_| SyncError::Config("git".into()))?;
        if !out.status.success() {
            return Err(git_error(&out));
        }
        Ok(!String::from_utf8_lossy(&out.stdout).trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches() {
        for ok in ["main", "notes/floatnotes", "v1.2", "my_notes-2"] {
            assert!(valid_branch(ok), "{ok}");
        }
        for bad in ["", "-x", "/a", "a/", "a..b", "a b", "a.lock", ".hidden", "a//b", "a;rm"] {
            assert!(!valid_branch(bad), "{bad}");
        }
    }

    #[test]
    fn notes_folder_must_not_hold_app_data() {
        let data = std::env::temp_dir().join(format!("fn-data-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let s = |dir: &str| SyncSettings { git_dir: dir.into(), ..Default::default() };
        assert!(Target::from_settings(&s(data.to_str().unwrap()), &data).is_err());
        assert!(Target::from_settings(&s(data.join("notes").to_str().unwrap()), &data).is_err());
        assert!(Target::from_settings(&s(data.parent().unwrap().to_str().unwrap()), &data).is_err());
        assert!(Target::from_settings(&s("relative/path"), &data).is_err());
        assert!(Target::from_settings(&s(""), &data).is_err());
        let other = std::env::temp_dir().join(format!("fn-notes-{}", std::process::id()));
        assert!(Target::from_settings(&s(other.to_str().unwrap()), &data).is_ok());
        let bad_remote = SyncSettings { git_remote: "--upload-pack=x".into(), ..s(other.to_str().unwrap()) };
        assert!(Target::from_settings(&bad_remote, &data).is_err());
        let _ = fs::remove_dir_all(data);
    }
}
