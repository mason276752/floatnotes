//! Sync with any S3-compatible object store (AWS S3, Cloudflare R2, Backblaze
//! B2, MinIO, Wasabi, …).
//!
//! Remote layout under `<bucket>/<prefix>/`:
//!
//! ```text
//! notes.json         the whole notes document (merged by the UI, see ui/app.js mergeDocs)
//! images/<name>      pasted images; immutable, uniquely named
//! ```
//!
//! Requests are signed with AWS Signature V4 (implemented here; ~100 lines) and
//! sent with `ureq` over the system TLS stack. Writes of notes.json use
//! `If-Match` / `If-None-Match` so two devices can't silently overwrite each
//! other; on a precondition failure the caller re-fetches and merges again.
//!
//! The secret access key never touches settings.json: it lives in the macOS
//! Keychain (or comes from `FLOATNOTES_S3_SECRET`, for testing).

use std::collections::HashSet;
use std::fmt;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::storage::{self, SyncSettings};

const KEYCHAIN_SERVICE: &str = "app.floatnotes.s3";
const KEYCHAIN_ACCOUNT: &str = "secret-access-key";
const NOTES_KEY: &str = "notes.json";
const MAX_OBJECT: u64 = 256 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum SyncError {
    /// notes.json changed between our read and our write.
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

pub fn load_secret() -> Option<String> {
    if let Ok(s) = std::env::var("FLOATNOTES_S3_SECRET") {
        return Some(s);
    }
    security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .filter(|s| !s.is_empty())
}

pub fn store_secret(secret: &str) -> Result<(), String> {
    if std::env::var("FLOATNOTES_S3_SECRET").is_ok() {
        return Ok(()); // test override: never touch the real Keychain
    }
    if secret.is_empty() {
        let _ = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT);
        return Ok(());
    }
    security_framework::passwords::set_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT, secret.as_bytes())
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Target
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Target {
    https: bool,
    /// host[:port] exactly as it goes in the URL / Host header.
    authority: String,
    /// Optional path in front of the bucket, from the endpoint URL.
    base_path: String,
    region: String,
    bucket: String,
    prefix: String,
    access_key: String,
    secret: String,
    path_style: bool,
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print the secret.
        write!(
            f,
            "Target({}://{}/{}/{})",
            if self.https { "https" } else { "http" },
            self.authority,
            self.bucket,
            self.prefix
        )
    }
}

impl Target {
    pub fn from_settings(s: &SyncSettings, secret: Option<String>) -> Result<Target, SyncError> {
        let endpoint = s.endpoint.trim();
        if endpoint.is_empty() {
            return Err(SyncError::Config("endpoint".into()));
        }
        if s.bucket.trim().is_empty() {
            return Err(SyncError::Config("bucket".into()));
        }
        if s.access_key.trim().is_empty() {
            return Err(SyncError::Config("accessKey".into()));
        }
        let secret = secret.ok_or(SyncError::NoSecret)?;
        let (https, rest) = if let Some(r) = endpoint.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = endpoint.strip_prefix("http://") {
            (false, r)
        } else if endpoint.contains("://") {
            return Err(SyncError::Config("endpoint".into()));
        } else {
            (true, endpoint)
        };
        let (authority, base_path) = match rest.find('/') {
            Some(i) => (&rest[..i], rest[i..].trim_end_matches('/')),
            None => (rest, ""),
        };
        if authority.is_empty() || authority.contains(['?', '#', '@', ' ']) {
            return Err(SyncError::Config("endpoint".into()));
        }
        // Drop default ports so the signed Host header matches what's sent.
        let authority =
            authority.strip_suffix(if https { ":443" } else { ":80" }).unwrap_or(authority).to_ascii_lowercase();
        let region = if s.region.trim().is_empty() { "us-east-1".to_string() } else { s.region.trim().to_string() };
        Ok(Target {
            https,
            authority,
            base_path: base_path.to_string(),
            region,
            bucket: s.bucket.trim().to_string(),
            prefix: s.prefix.trim().trim_matches('/').to_string(),
            access_key: s.access_key.trim().to_string(),
            secret,
            path_style: s.path_style,
        })
    }

    /// Identifies "the same remote" so sync state resets when it changes.
    pub fn id(&self) -> String {
        format!("{}|{}|{}|{}|{}", self.authority, self.base_path, self.bucket, self.prefix, self.access_key)
    }

    fn object_key(&self, name: &str) -> String {
        if self.prefix.is_empty() { name.to_string() } else { format!("{}/{}", self.prefix, name) }
    }

    /// (url, host header, canonical URI) for an object.
    fn locate(&self, key: &str) -> (String, String, String) {
        let scheme = if self.https { "https" } else { "http" };
        let encoded_key = key.split('/').map(uri_encode).collect::<Vec<_>>().join("/");
        let (host, path) = if self.path_style {
            (self.authority.clone(), format!("{}/{}/{}", self.base_path, uri_encode(&self.bucket), encoded_key))
        } else {
            (format!("{}.{}", self.bucket, self.authority), format!("{}/{}", self.base_path, encoded_key))
        };
        (format!("{scheme}://{host}{path}"), host, path)
    }

    /// SigV4 headers for a request. `extra` are additional headers to send *and* sign.
    fn sign(
        &self,
        method: &str,
        host: &str,
        canonical_uri: &str,
        payload_sha256: &str,
        extra: &[(&str, String)],
        now: SystemTime,
    ) -> Vec<(String, String)> {
        let secs = now.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let (date, amz_date) = storage::amz_dates(secs);

        let mut headers: Vec<(String, String)> = vec![
            ("host".into(), host.to_string()),
            ("x-amz-content-sha256".into(), payload_sha256.to_string()),
            ("x-amz-date".into(), amz_date.clone()),
        ];
        for (k, v) in extra {
            headers.push((k.to_ascii_lowercase(), v.trim().to_string()));
        }
        headers.sort_by(|a, b| a.0.cmp(&b.0));

        let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
        let signed_headers = headers.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");
        let canonical_request =
            format!("{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_sha256}");

        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let string_to_sign =
            format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", hex(&Sha256::digest(canonical_request.as_bytes())));

        let k_date = hmac(format!("AWS4{}", self.secret).as_bytes(), date.as_bytes());
        let k_region = hmac(&k_date, self.region.as_bytes());
        let k_service = hmac(&k_region, b"s3");
        let k_signing = hmac(&k_service, b"aws4_request");
        let signature = hex(&hmac(&k_signing, string_to_sign.as_bytes()));

        let mut out: Vec<(String, String)> = headers.into_iter().filter(|(k, _)| k != "host").collect();
        out.push((
            "authorization".into(),
            format!(
                "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
                self.access_key
            ),
        ));
        out
    }
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = <hmac::Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// RFC 3986 encoding as SigV4 wants it (unreserved characters kept, uppercase hex).
fn uri_encode(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

pub enum Precondition {
    None,
    IfMatch(String),
    IfNoneMatch,
}

/// An object's bytes and ETag.
pub type Object = (Vec<u8>, Option<String>);

pub struct Client {
    agent: ureq::Agent,
    target: Target,
}

impl Client {
    pub fn new(target: Target) -> Client {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(concat!("FloatNotes/", env!("CARGO_PKG_VERSION")))
            .tls_config(tls)
            .build()
            .into();
        Client { agent, target }
    }

    /// `Ok(None)` when the object doesn't exist.
    pub fn get(&self, name: &str) -> Result<Option<Object>, SyncError> {
        let key = self.target.object_key(name);
        let (url, host, uri) = self.target.locate(&key);
        let empty = hex(&Sha256::digest(b""));
        let mut req = self.agent.get(&url);
        for (k, v) in self.target.sign("GET", &host, &uri, &empty, &[], SystemTime::now()) {
            req = req.header(k, v);
        }
        let mut resp = req.call().map_err(net_err)?;
        let status = resp.status().as_u16();
        let etag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string);
        let body = resp.body_mut().with_config().limit(MAX_OBJECT).read_to_vec().map_err(net_err)?;
        match status {
            200 => Ok(Some((body, etag))),
            404 => {
                // A missing *bucket* is a configuration problem, not an empty remote.
                if s3_error_code(&body).as_deref() == Some("NoSuchBucket") {
                    Err(SyncError::Config("bucket".into()))
                } else {
                    Ok(None)
                }
            }
            _ => Err(status_err(status, &body)),
        }
    }

    /// Returns the new ETag when the server reports one.
    pub fn put(
        &self,
        name: &str,
        body: &[u8],
        content_type: &str,
        cond: &Precondition,
    ) -> Result<Option<String>, SyncError> {
        let key = self.target.object_key(name);
        let (url, host, uri) = self.target.locate(&key);
        let payload = hex(&Sha256::digest(body));
        let mut extra: Vec<(&str, String)> = vec![("content-type", content_type.to_string())];
        match cond {
            Precondition::None => {}
            Precondition::IfMatch(etag) => extra.push(("if-match", etag.clone())),
            Precondition::IfNoneMatch => extra.push(("if-none-match", "*".into())),
        }
        let mut req = self.agent.put(&url);
        for (k, v) in self.target.sign("PUT", &host, &uri, &payload, &extra, SystemTime::now()) {
            req = req.header(k, v);
        }
        let mut resp = req.send(body).map_err(net_err)?;
        let status = resp.status().as_u16();
        let etag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_string);
        let rbody = resp.body_mut().with_config().limit(1 << 20).read_to_vec().unwrap_or_default();
        match (status, cond) {
            (200..=299, _) => Ok(etag),
            (412, _) => Err(SyncError::Conflict),
            // Some stores (MinIO) answer a create-only PUT on a missing key with
            // 404 NoSuchKey instead of creating it: the key is absent, so create it.
            (404, Precondition::IfNoneMatch) if s3_error_code(&rbody).as_deref() == Some("NoSuchKey") => {
                self.put(name, body, content_type, &Precondition::None)
            }
            // The object we read was deleted meanwhile: re-read and merge again.
            (404, Precondition::IfMatch(_)) if s3_error_code(&rbody).as_deref() == Some("NoSuchKey") => {
                Err(SyncError::Conflict)
            }
            // Stores that don't implement conditional writes: fall back to a plain PUT.
            (501, Precondition::IfMatch(_) | Precondition::IfNoneMatch) => {
                self.put(name, body, content_type, &Precondition::None)
            }
            _ => Err(status_err(status, &rbody)),
        }
    }
}

fn net_err(e: ureq::Error) -> SyncError {
    SyncError::Network(e.to_string())
}

fn s3_error_code(body: &[u8]) -> Option<String> {
    xml_tag(&String::from_utf8_lossy(body), "Code")
}

fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{tag}>"))? + start;
    Some(xml[start..end].trim().to_string())
}

fn status_err(status: u16, body: &[u8]) -> SyncError {
    let text = String::from_utf8_lossy(body);
    let code = xml_tag(&text, "Code").unwrap_or_default();
    let message = xml_tag(&text, "Message").unwrap_or_default();
    let detail =
        [code.as_str(), message.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(": ");
    match status {
        401 | 403 => SyncError::Auth(if detail.is_empty() { format!("HTTP {status}") } else { detail }),
        404 if code == "NoSuchBucket" => SyncError::Config("bucket".into()),
        _ => SyncError::Http(status, detail),
    }
}

// ---------------------------------------------------------------------------
// Jobs (run on worker threads)
// ---------------------------------------------------------------------------

pub struct Fetched {
    pub doc: Option<serde_json::Value>,
    pub etag: Option<String>,
}

pub fn fetch_notes(client: &Client) -> Result<Fetched, SyncError> {
    match client.get(NOTES_KEY)? {
        None => Ok(Fetched { doc: None, etag: None }),
        Some((bytes, etag)) => {
            let doc = serde_json::from_slice(&bytes).map_err(|e| SyncError::RemoteCorrupt(e.to_string()))?;
            Ok(Fetched { doc: Some(doc), etag })
        }
    }
}

pub struct Pushed {
    pub etag: Option<String>,
    pub uploaded: Vec<String>,
    pub downloaded: Vec<String>,
}

/// Upload the merged document (when `doc` is Some) and reconcile images.
pub fn push(
    client: &Client,
    doc: Option<&[u8]>,
    cond: Precondition,
    images_dir: &Path,
    referenced: &[String],
    already_uploaded: &HashSet<String>,
) -> Result<Pushed, SyncError> {
    let etag = match doc {
        Some(bytes) => client.put(NOTES_KEY, bytes, "application/json", &cond)?,
        None => None,
    };
    let mut uploaded = Vec::new();
    let mut downloaded = Vec::new();
    for name in referenced {
        let local = images_dir.join(name);
        if local.exists() {
            if !already_uploaded.contains(name) {
                let bytes = std::fs::read(&local).map_err(|e| SyncError::Network(e.to_string()))?;
                client.put(&format!("images/{name}"), &bytes, mime_for_image(name), &Precondition::None)?;
                uploaded.push(name.clone());
            }
        } else if let Some((bytes, _)) = client.get(&format!("images/{name}"))?
            && storage::write_image_to(images_dir, name, &bytes).is_ok()
        {
            downloaded.push(name.clone());
        }
    }
    Ok(Pushed { etag, uploaded, downloaded })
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
pub fn referenced_images(doc: &serde_json::Value) -> Vec<String> {
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => {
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
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            serde_json::Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(doc, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Persistent sync state (sync-state.json)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    /// Which remote this state belongs to (see `Target::id`).
    pub target: String,
    pub etag: Option<String>,
    pub last_sync: Option<u64>,
    pub uploaded: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(path_style: bool) -> Target {
        let s = SyncSettings {
            enabled: true,
            endpoint: "https://s3.amazonaws.com".into(),
            region: "us-east-1".into(),
            bucket: "examplebucket".into(),
            prefix: "".into(),
            access_key: "AKIAIOSFODNN7EXAMPLE".into(),
            path_style,
            interval_min: 5,
        };
        Target::from_settings(&s, Some("wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into())).unwrap()
    }

    /// The worked example from the AWS docs ("GET Object", SigV4 header auth).
    #[test]
    fn sigv4_matches_aws_example() {
        let t = target(false);
        let (url, host, uri) = t.locate("test.txt");
        assert_eq!(url, "https://examplebucket.s3.amazonaws.com/test.txt");
        let when = UNIX_EPOCH + Duration::from_secs(1_369_353_600); // 2013-05-24T00:00:00Z
        let empty = hex(&Sha256::digest(b""));
        let headers = t.sign("GET", &host, &uri, &empty, &[("range", "bytes=0-9".into())], when);
        let auth = headers.iter().find(|(k, _)| k == "authorization").unwrap().1.clone();
        assert_eq!(
            auth,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[test]
    fn endpoint_parsing() {
        let mut s = SyncSettings {
            endpoint: "http://127.0.0.1:9000/".into(),
            bucket: "notes".into(),
            access_key: "k".into(),
            prefix: "/floatnotes/".into(),
            ..Default::default()
        };
        let t = Target::from_settings(&s, Some("x".into())).unwrap();
        assert_eq!(
            t.locate(&t.object_key("images/a b.png")).0,
            "http://127.0.0.1:9000/notes/floatnotes/images/a%20b.png"
        );
        s.endpoint = "s3.example.com:443".into();
        let t = Target::from_settings(&s, Some("x".into())).unwrap();
        assert_eq!(t.locate("k").1, "s3.example.com");
        s.endpoint = "ftp://x".into();
        assert!(matches!(Target::from_settings(&s, Some("x".into())), Err(SyncError::Config(_))));
        s.endpoint = "https://x".into();
        assert!(matches!(Target::from_settings(&s, None), Err(SyncError::NoSecret)));
    }

    #[test]
    fn finds_image_references() {
        let doc = serde_json::json!({"folders":[{"notes":[{"text":"a ![](img/x-1.png) b img/y.jpg."}]}]});
        assert_eq!(referenced_images(&doc), vec!["x-1.png", "y.jpg"]);
    }

    #[test]
    fn s3_error_details() {
        let body = b"<?xml version=\"1.0\"?><Error><Code>SignatureDoesNotMatch</Code><Message>nope</Message></Error>";
        assert!(matches!(status_err(403, body), SyncError::Auth(d) if d == "SignatureDoesNotMatch: nope"));
    }
}
