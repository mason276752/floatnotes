//! SideNotes-compatible themes: the ones bundled in ui/themes (Apptorium's
//! MIT-licensed set) plus the user's own in the data folder's themes/, and a
//! downloader for the themes on Apptorium's website that aren't bundled.
//!
//! The web UI interprets a theme's JSON (ui/js/theme.js); here they're only
//! listed, read and validated.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::Value;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::storage::{self, Storage};

const SITE: &str = "https://www.apptorium.com";
/// The themes page (…/themes/all is a zip of all of them, not a list).
const SITE_LIST: &str = "https://www.apptorium.com/sidenotes/themes";

/// File names of the themes compiled into the binary.
pub fn bundled() -> Vec<&'static str> {
    crate::assets::ASSETS
        .iter()
        .filter_map(|(path, _)| path.strip_prefix("themes/"))
        .filter(|name| name.ends_with(".sntheme") && !name.contains('/'))
        .collect()
}

fn bundled_bytes(name: &str) -> Option<&'static [u8]> {
    crate::embedded(&format!("themes/{name}"))
}

/// Every theme to offer: (file name, bundled?). A user theme with a bundled
/// one's name replaces it.
pub fn all(storage: &Storage) -> Vec<(String, bool)> {
    let user = storage.list_themes();
    let mut out: Vec<(String, bool)> = user.iter().map(|n| (n.clone(), false)).collect();
    for name in bundled() {
        if !user.iter().any(|u| u == name) {
            out.push((name.to_string(), true));
        }
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// A theme's JSON: the user's file if there is one, else the bundled copy.
/// None when no theme has that name.
pub fn read(storage: &Storage, name: &str) -> Option<Result<Value, String>> {
    if let Some(path) = storage.theme_path(name)
        && path.exists()
    {
        return Some(std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| storage::parse_theme(&t)));
    }
    let bytes = bundled_bytes(name)?;
    Some(storage::parse_theme(&String::from_utf8_lossy(bytes)))
}

/// "Rose Pine Dawn.sntheme" / "rose-pine-dawn" -> "rose-pine-dawn".
pub fn slug(name: &str) -> String {
    let stem = name.strip_suffix(".sntheme").unwrap_or(name).to_lowercase();
    let mut out = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Theme slugs linked from the website's list ("/sidenotes/themes/<slug>/download").
pub fn site_slugs(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, _) in html.match_indices("/sidenotes/themes/") {
        let rest = &html[i + "/sidenotes/themes/".len()..];
        let end =
            rest.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')).unwrap_or(rest.len());
        let (slug, tail) = rest.split_at(end);
        if !slug.is_empty() && tail.starts_with("/download") && !out.iter().any(|s| s == slug) {
            out.push(slug.to_string());
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Download the website's themes that aren't bundled or installed yet into
/// the user's themes folder. Returns the file names added.
pub fn download_missing(storage: &Storage, have: &[String]) -> Result<Vec<String>, String> {
    // One agent follows redirects (pages, files); the other doesn't, to read
    // where a theme's /download link points.
    let agent = |redirects: u32| -> ureq::Agent {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(redirects)
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent(concat!("FloatNotes/", env!("CARGO_PKG_VERSION")))
            .tls_config(tls)
            .build()
            .into()
    };
    let (follow, stay) = (agent(5), agent(0));
    let get = |agent: &ureq::Agent, url: &str, limit: u64| -> Result<(u16, Option<String>, String), String> {
        let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let location = resp.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_string);
        let body = resp.body_mut().with_config().limit(limit).read_to_string().map_err(|e| e.to_string())?;
        Ok((status, location, body))
    };

    let (status, _, html) = get(&follow, SITE_LIST, 16 << 20)?;
    if status != 200 {
        return Err(format!("{SITE_LIST}: HTTP {status}"));
    }
    let have: HashSet<String> = have.iter().map(|n| slug(n)).collect();
    let mut added = Vec::new();
    for site_slug in site_slugs(&html) {
        if have.contains(&site_slug) {
            continue;
        }
        // /download redirects to the file itself, whose name is the theme's.
        let (status, location, _) = get(&stay, &format!("{SITE}/sidenotes/themes/{site_slug}/download"), 1 << 16)?;
        let Some(location) = location.filter(|_| (300..400).contains(&status)) else { continue };
        let url = if location.starts_with('/') { format!("{SITE}{location}") } else { location };
        if !url.starts_with("https://") {
            continue;
        }
        let file = percent_decode(url.rsplit('/').next().unwrap_or_default());
        let Ok((status, _, content)) = get(&follow, &url, 1 << 20) else { continue };
        if status != 200 {
            continue;
        }
        if let Ok(saved) = storage.install_theme(&file, &content) {
            added.push(saved);
        }
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_themes_parse() {
        let names = bundled();
        assert!(names.len() >= 29, "bundled themes missing: {names:?}");
        for name in names {
            let bytes = bundled_bytes(name).unwrap();
            assert!(storage::parse_theme(&String::from_utf8_lossy(bytes)).is_ok(), "{name}");
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Rose Pine Dawn.sntheme"), "rose-pine-dawn");
        assert_eq!(slug("Dark and Smooth.sntheme"), "dark-and-smooth");
        assert_eq!(slug("tokyo-night-storm"), "tokyo-night-storm");
        let html = r#"<a href="/sidenotes/themes/nord/download">x</a><a href="https://www.apptorium.com/sidenotes/themes/nord/download"></a>
            <a href="/sidenotes/themes/autumn-orchard/install"></a><a href="/sidenotes/themes/autumn-orchard/download"></a>
            <a href="/sidenotes/themes/all"></a>"#;
        assert_eq!(site_slugs(html), ["nord", "autumn-orchard"]);
        assert_eq!(percent_decode("Autumn%20Orchard.sntheme"), "Autumn Orchard.sntheme");
    }
}
