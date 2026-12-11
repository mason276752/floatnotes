//! A small S3 client: AWS Signature V4, GET / PUT / DELETE of objects and
//! ListObjectsV2, over the system TLS stack (ureq + native-tls).
//!
//! Works with AWS S3, Cloudflare R2, Backblaze B2, MinIO, Wasabi … in either
//! path-style (`https://endpoint/bucket/key`) or virtual-hosted style.

use std::collections::HashMap;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{KeyInit, Mac};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::SyncError;
use crate::storage::{self, SyncSettings};

const MAX_OBJECT: u64 = 256 * 1024 * 1024;
/// Metadata FloatNotes puts on every note file it writes: the SHA-256 of the content.
const META_HASH: &str = "x-amz-meta-floatnotes-sha256";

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
        let scheme = if self.https { "https" } else { "http" };
        write!(f, "Target({scheme}://{}/{}/{})", self.authority, self.bucket, self.prefix)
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

    /// "<prefix>/" (or "" without a prefix).
    fn prefix_dir(&self) -> String {
        if self.prefix.is_empty() { String::new() } else { format!("{}/", self.prefix) }
    }

    fn object_key(&self, name: &str) -> String {
        format!("{}{name}", self.prefix_dir())
    }

    /// (url without query, host header, canonical URI) for an object, or the bucket when `key` is None.
    fn locate(&self, key: Option<&str>) -> (String, String, String) {
        let scheme = if self.https { "https" } else { "http" };
        let encoded_key = key.map(|k| k.split('/').map(uri_encode).collect::<Vec<_>>().join("/"));
        let (host, path) = match (self.path_style, encoded_key) {
            (true, Some(k)) => (self.authority.clone(), format!("{}/{}/{k}", self.base_path, uri_encode(&self.bucket))),
            (true, None) => (self.authority.clone(), format!("{}/{}", self.base_path, uri_encode(&self.bucket))),
            (false, Some(k)) => (format!("{}.{}", self.bucket, self.authority), format!("{}/{k}", self.base_path)),
            (false, None) => (format!("{}.{}", self.bucket, self.authority), format!("{}/", self.base_path)),
        };
        (format!("{scheme}://{host}{path}"), host, path)
    }

    /// SigV4 headers for a request. `extra` are additional headers to send *and* sign.
    #[allow(clippy::too_many_arguments)]
    fn sign(
        &self,
        method: &str,
        host: &str,
        canonical_uri: &str,
        canonical_query: &str,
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
        let canonical_request = format!(
            "{method}\n{canonical_uri}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{payload_sha256}"
        );

        let scope = format!("{date}/{}/s3/aws4_request", self.region);
        let string_to_sign =
            format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", sha256_hex(canonical_request.as_bytes()));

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

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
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

/// Percent-decoding as S3 does for `encoding-type=url` (with '+' meaning space).
fn url_decode(s: &str) -> String {
    let hexval = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => match (hexval(bytes[i + 1]), hexval(bytes[i + 2])) {
                (Some(hi), Some(lo)) => {
                    out.push(hi * 16 + lo);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// ETags compare without their quotes.
pub fn bare_etag(s: &str) -> String {
    s.trim().trim_start_matches("W/").trim_matches('"').to_string()
}

// ---------------------------------------------------------------------------
// XML (just enough for S3 responses)
// ---------------------------------------------------------------------------

fn xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{tag}>"))? + start;
    Some(xml[start..end].trim())
}

fn xml_blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(s) = rest.find(&open) {
        let body = &rest[s + open.len()..];
        let Some(e) = body.find(&close) else { break };
        out.push(&body[..e]);
        rest = &body[e + close.len()..];
    }
    out
}

fn xml_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// "2026-12-11T03:50:51.123Z" -> milliseconds since the epoch.
fn parse_iso8601_ms(s: &str) -> Option<u64> {
    let (date, time) = s.trim().trim_end_matches('Z').split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let (hms, frac) = time.split_once('.').unwrap_or((time, "0"));
    let mut t = hms.split(':').map(|p| p.parse::<u64>());
    let (hh, mm, ss) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    let ms: u64 = format!("{:0<3}", &frac[..frac.len().min(3)]).parse().ok()?;
    let days = storage::days_from_civil(y, m as u32, day as u32);
    if days < 0 {
        return None;
    }
    Some(((days as u64 * 86_400 + hh * 3600 + mm * 60 + ss) * 1000) + ms)
}

fn s3_error_code(body: &[u8]) -> Option<String> {
    xml_tag(&String::from_utf8_lossy(body), "Code").map(str::to_string)
}

fn status_err(status: u16, body: &[u8]) -> SyncError {
    let text = String::from_utf8_lossy(body);
    let code = xml_tag(&text, "Code").unwrap_or_default().to_string();
    let message = xml_tag(&text, "Message").unwrap_or_default().to_string();
    let detail =
        [code.as_str(), message.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(": ");
    match status {
        401 | 403 => SyncError::Auth(if detail.is_empty() { format!("HTTP {status}") } else { detail }),
        404 if code == "NoSuchBucket" => SyncError::Config("bucket".into()),
        _ => SyncError::Http(status, detail),
    }
}

// ---------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------

pub enum Precondition {
    None,
    /// Only if the object still has this ETag.
    IfMatch(String),
    /// Only if the object doesn't exist.
    IfNoneMatch,
}

pub struct Object {
    pub body: Vec<u8>,
    pub etag: Option<String>,
    /// Content hash FloatNotes stored as metadata when it wrote the object.
    pub meta_hash: Option<String>,
}

/// One entry of a bucket listing.
#[derive(Clone, Debug)]
pub struct Listed {
    pub etag: String,
    pub modified_ms: u64,
}

struct Response {
    status: u16,
    etag: Option<String>,
    meta_hash: Option<String>,
    body: Vec<u8>,
}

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

    fn send(
        &self,
        method: &str,
        name: Option<&str>,
        query: &[(&str, String)],
        body: &[u8],
        extra: &[(&str, String)],
    ) -> Result<Response, SyncError> {
        let key = name.map(|n| self.target.object_key(n));
        let (url, host, uri) = self.target.locate(key.as_deref());
        let mut pairs: Vec<(String, String)> = query.iter().map(|(k, v)| (uri_encode(k), uri_encode(v))).collect();
        pairs.sort();
        let canonical_query = pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
        let url = if canonical_query.is_empty() { url } else { format!("{url}?{canonical_query}") };
        let payload = sha256_hex(body);
        let headers = self.target.sign(method, &host, &uri, &canonical_query, &payload, extra, SystemTime::now());

        let mut resp = match method {
            "PUT" => {
                let mut req = self.agent.put(&url);
                for (k, v) in headers {
                    req = req.header(k, v);
                }
                req.send(body)
            }
            "DELETE" => {
                let mut req = self.agent.delete(&url);
                for (k, v) in headers {
                    req = req.header(k, v);
                }
                req.call()
            }
            _ => {
                let mut req = self.agent.get(&url);
                for (k, v) in headers {
                    req = req.header(k, v);
                }
                req.call()
            }
        }
        .map_err(|e| SyncError::Network(e.to_string()))?;
        let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let etag = header("etag").map(|e| bare_etag(&e));
        let meta_hash = header(META_HASH);
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_OBJECT)
            .read_to_vec()
            .map_err(|e| SyncError::Network(e.to_string()))?;
        Ok(Response { status, etag, meta_hash, body })
    }

    /// `Ok(None)` when the object doesn't exist.
    pub fn get(&self, name: &str) -> Result<Option<Object>, SyncError> {
        let r = self.send("GET", Some(name), &[], b"", &[])?;
        match r.status {
            200 => Ok(Some(Object { body: r.body, etag: r.etag, meta_hash: r.meta_hash })),
            // A missing *bucket* is a configuration problem, not an empty remote.
            404 if s3_error_code(&r.body).as_deref() != Some("NoSuchBucket") => Ok(None),
            status => Err(status_err(status, &r.body)),
        }
    }

    /// Write an object; returns its new ETag when the server reports one.
    /// `hash` is stored as metadata so other devices can tell our writes from hand edits.
    pub fn put(
        &self,
        name: &str,
        body: &[u8],
        content_type: &str,
        cond: &Precondition,
        hash: Option<&str>,
    ) -> Result<Option<String>, SyncError> {
        let mut extra: Vec<(&str, String)> = vec![("content-type", content_type.to_string())];
        match cond {
            Precondition::None => {}
            Precondition::IfMatch(etag) => extra.push(("if-match", format!("\"{}\"", bare_etag(etag)))),
            Precondition::IfNoneMatch => extra.push(("if-none-match", "*".into())),
        }
        if let Some(h) = hash {
            extra.push((META_HASH, h.to_string()));
        }
        let r = self.send("PUT", Some(name), &[], body, &extra)?;
        match (r.status, cond) {
            (200..=299, _) => Ok(r.etag),
            (412, _) => Err(SyncError::Conflict),
            // Some stores (MinIO) answer a create-only PUT on a missing key with
            // 404 NoSuchKey instead of creating it: the key is absent, so create it.
            (404, Precondition::IfNoneMatch) if s3_error_code(&r.body).as_deref() == Some("NoSuchKey") => {
                self.put(name, body, content_type, &Precondition::None, hash)
            }
            // The object we read was deleted meanwhile: re-read and merge again.
            (404, Precondition::IfMatch(_)) if s3_error_code(&r.body).as_deref() == Some("NoSuchKey") => {
                Err(SyncError::Conflict)
            }
            // Stores that don't implement conditional writes: fall back to a plain PUT.
            (501, Precondition::IfMatch(_) | Precondition::IfNoneMatch) => {
                self.put(name, body, content_type, &Precondition::None, hash)
            }
            (status, _) => Err(status_err(status, &r.body)),
        }
    }

    pub fn delete(&self, name: &str) -> Result<(), SyncError> {
        let r = self.send("DELETE", Some(name), &[], b"", &[])?;
        match r.status {
            200..=299 | 404 => Ok(()),
            status => Err(status_err(status, &r.body)),
        }
    }

    /// Every object under the prefix: name (relative to the prefix) -> ETag and modification time.
    pub fn list(&self) -> Result<HashMap<String, Listed>, SyncError> {
        let prefix = self.target.prefix_dir();
        let mut out = HashMap::new();
        let mut token: Option<String> = None;
        loop {
            let mut query = vec![("list-type", "2".to_string()), ("encoding-type", "url".to_string())];
            if !prefix.is_empty() {
                query.push(("prefix", prefix.clone()));
            }
            if let Some(t) = &token {
                query.push(("continuation-token", t.clone()));
            }
            let r = self.send("GET", None, &query, b"", &[])?;
            if r.status != 200 {
                return Err(status_err(r.status, &r.body));
            }
            let xml = String::from_utf8_lossy(&r.body).into_owned();
            let (entries, next) = parse_listing(&xml);
            for (key, listed) in entries {
                if let Some(name) = key.strip_prefix(&prefix)
                    && !name.is_empty()
                {
                    out.insert(name.to_string(), listed);
                }
            }
            match next {
                Some(t) => token = Some(t),
                None => break,
            }
        }
        Ok(out)
    }
}

/// ListObjectsV2 XML -> ([(key, listed)], next continuation token).
fn parse_listing(xml: &str) -> (Vec<(String, Listed)>, Option<String>) {
    let entries = xml_blocks(xml, "Contents")
        .into_iter()
        .filter_map(|block| {
            let key = url_decode(&xml_unescape(xml_tag(block, "Key")?));
            let etag = bare_etag(&xml_unescape(xml_tag(block, "ETag").unwrap_or_default()));
            let modified_ms = xml_tag(block, "LastModified").and_then(parse_iso8601_ms).unwrap_or(0);
            Some((key, Listed { etag, modified_ms }))
        })
        .collect();
    let truncated = xml_tag(xml, "IsTruncated") == Some("true");
    let next = if truncated { xml_tag(xml, "NextContinuationToken").map(xml_unescape) } else { None };
    (entries, next)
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
            ..Default::default()
        };
        Target::from_settings(&s, Some("wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into())).unwrap()
    }

    /// The worked example from the AWS docs ("GET Object", SigV4 header auth).
    #[test]
    fn sigv4_matches_aws_example() {
        let t = target(false);
        let (url, host, uri) = t.locate(Some("test.txt"));
        assert_eq!(url, "https://examplebucket.s3.amazonaws.com/test.txt");
        let when = UNIX_EPOCH + Duration::from_secs(1_369_353_600); // 2013-05-24T00:00:00Z
        let headers = t.sign("GET", &host, &uri, "", &sha256_hex(b""), &[("range", "bytes=0-9".into())], when);
        let auth = headers.iter().find(|(k, _)| k == "authorization").unwrap().1.clone();
        assert_eq!(
            auth,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    /// AWS docs example "GET Bucket (List Objects)" with a query string.
    #[test]
    fn sigv4_with_query_matches_aws_example() {
        let t = target(false);
        let (_, host, uri) = t.locate(None);
        assert_eq!(uri, "/");
        let when = UNIX_EPOCH + Duration::from_secs(1_369_353_600);
        let query = "max-keys=2&prefix=J";
        let headers = t.sign("GET", &host, &uri, query, &sha256_hex(b""), &[], when);
        let auth = headers.iter().find(|(k, _)| k == "authorization").unwrap().1.clone();
        assert!(auth.ends_with("Signature=34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"), "{auth}");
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
            t.locate(Some(&t.object_key("notes/工作/a b.md"))).0,
            "http://127.0.0.1:9000/notes/floatnotes/notes/%E5%B7%A5%E4%BD%9C/a%20b.md"
        );
        assert_eq!(t.locate(None).2, "/notes");
        s.endpoint = "s3.example.com:443".into();
        let t = Target::from_settings(&s, Some("x".into())).unwrap();
        assert_eq!(t.locate(Some("k")).1, "s3.example.com");
        s.endpoint = "ftp://x".into();
        assert!(matches!(Target::from_settings(&s, Some("x".into())), Err(SyncError::Config(_))));
        s.endpoint = "https://x".into();
        assert!(matches!(Target::from_settings(&s, None), Err(SyncError::NoSecret)));
    }

    #[test]
    fn listing_xml() {
        let xml = r#"<?xml version="1.0"?><ListBucketResult><Name>b</Name><IsTruncated>true</IsTruncated>
            <Contents><Key>fn/notes/%E5%B7%A5%E4%BD%9C/Plan+A.md</Key><LastModified>2026-12-11T03:50:51.250Z</LastModified>
            <ETag>&quot;abc123&quot;</ETag><Size>10</Size></Contents>
            <Contents><Key>fn/manifest.json</Key><LastModified>2026-12-11T03:50:52Z</LastModified><ETag>"def"</ETag></Contents>
            <NextContinuationToken>tok&amp;en</NextContinuationToken></ListBucketResult>"#;
        let (entries, next) = parse_listing(xml);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "fn/notes/工作/Plan A.md");
        assert_eq!(entries[0].1.etag, "abc123");
        assert_eq!(entries[0].1.modified_ms, 1_796_961_051_250);
        assert_eq!(entries[1].1.etag, "def");
        assert_eq!(next.as_deref(), Some("tok&en"));
    }

    #[test]
    fn s3_error_details() {
        let body = b"<?xml version=\"1.0\"?><Error><Code>SignatureDoesNotMatch</Code><Message>nope</Message></Error>";
        assert!(matches!(status_err(403, body), SyncError::Auth(d) if d == "SignatureDoesNotMatch: nope"));
    }
}
