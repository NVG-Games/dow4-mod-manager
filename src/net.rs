//! Everything that talks to the network: the mod catalog, downloads, and the Nexus Mods API.
//!
//! All calls block, so the UI runs them on worker threads.

use crate::Res;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub const NEXUS_GAME: &str = "warhammer40000dawnofwariv";
pub const NEXUS_API: &str = "https://api.nexusmods.com/v1";
/// The community BepInEx pack for this game on Nexus Mods, offered as an alternative.
pub const NEXUS_BEPINEX_MOD_ID: u32 = 2;
/// NVG Games' catalog: our own BepInEx build for DoW4 and the mods we publish.
pub const DEFAULT_CATALOG_URL: &str = "https://raw.githubusercontent.com/NVG-Games/dow4-mod-manager/main/catalog/catalog.json";
/// Catalog id of the BepInEx package for DoW4.
pub const LOADER_CATALOG_ID: &str = "bepinex-dow4";

pub fn nexus_mod_url(mod_id: u32) -> String {
    format!("https://www.nexusmods.com/{NEXUS_GAME}/mods/{mod_id}")
}

pub fn nexus_files_url(mod_id: u32) -> String {
    format!("{}?tab=files", nexus_mod_url(mod_id))
}

fn agent() -> Res<ureq::Agent> {
    let tls = native_tls::TlsConnector::new().map_err(|e| format!("cannot start TLS: {e}"))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent(concat!("dow4mm/", env!("CARGO_PKG_VERSION")))
        .build())
}

fn is_url(src: &str) -> bool {
    src.starts_with("http://") || src.starts_with("https://")
}

fn http_error(what: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("{what}: the server answered {code}"),
        ureq::Error::Transport(t) => format!("{what}: {t}"),
    }
}

/// Text from an http(s) address or from a local file path.
pub fn fetch_text(src: &str) -> Res<String> {
    if !is_url(src) {
        return fs::read_to_string(src).map_err(|e| format!("cannot read {src}: {e}"));
    }
    agent()?
        .get(src)
        .call()
        .map_err(|e| http_error(src, e))?
        .into_string()
        .map_err(|e| format!("{src}: {e}"))
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Catalog {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub mods: Vec<CatalogMod>,
}

/// One mod in the catalog. `download_url` must point straight at a `.zip` or `.7z`.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CatalogMod {
    pub id: String,
    pub name: String,
    pub version: String,
    pub download_url: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// The same in Russian; without it the Russian window shows `description`.
    #[serde(default)]
    pub description_ru: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub nexus_id: Option<u32>,
    /// Hex SHA-256 of the archive; the download is rejected when it does not match.
    #[serde(default)]
    pub sha256: Option<String>,
}

pub fn parse_catalog(text: &str) -> Res<Catalog> {
    serde_json::from_str(text).map_err(|e| format!("the catalog is not valid: {e}"))
}

pub fn fetch_catalog(src: &str) -> Res<Catalog> {
    parse_catalog(&fetch_text(src)?)
}

/// File name from the last segment of an address, without its query string.
pub fn file_name_from_url(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit(['/', '\\']).next().unwrap_or("download.zip");
    let decoded = last.replace("%20", " ").replace("%28", "(").replace("%29", ")");
    let clean: String = decoded.chars().map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    if clean.is_empty() { "download.zip".into() } else { clean }
}

/// Download (or copy, for a local path) into `dest_dir`, checking the SHA-256 when one is given.
/// `progress` receives bytes so far and the total when the server reports it.
pub fn download(src: &str, dest_dir: &Path, sha256: Option<&str>, mut progress: impl FnMut(u64, Option<u64>)) -> Res<PathBuf> {
    fs::create_dir_all(dest_dir).map_err(|e| format!("cannot create {}: {e}", dest_dir.display()))?;
    let name = file_name_from_url(src);
    let (dest, part) = (dest_dir.join(&name), dest_dir.join(format!("{name}.part")));

    let (mut reader, total): (Box<dyn Read>, Option<u64>) = if is_url(src) {
        let resp = agent()?.get(src).call().map_err(|e| http_error(&name, e))?;
        let total = resp.header("Content-Length").and_then(|v| v.parse().ok());
        (Box::new(resp.into_reader()), total)
    } else {
        let file = fs::File::open(src).map_err(|e| format!("cannot open {src}: {e}"))?;
        let total = file.metadata().ok().map(|m| m.len());
        (Box::new(file), total)
    };

    let mut out = fs::File::create(&part).map_err(|e| format!("cannot write {}: {e}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("download of {name} was interrupted: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| format!("cannot write {}: {e}", part.display()))?;
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done, total);
    }
    drop(out);
    if let Some(expected) = sha256 {
        let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            let _ = fs::remove_file(&part);
            return Err(format!("{name}: checksum does not match the catalog, the download was discarded"));
        }
    }
    let _ = fs::remove_file(&dest);
    fs::rename(&part, &dest).map_err(|e| format!("cannot finish {}: {e}", dest.display()))?;
    Ok(dest)
}

// ---- Nexus Mods -------------------------------------------------------------------------

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NexusUser {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub is_premium: bool,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NexusMod {
    #[serde(default)]
    pub mod_id: u32,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub endorsement_count: Option<u64>,
    #[serde(default)]
    pub available: Option<bool>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NexusFile {
    #[serde(default)]
    pub file_id: u64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub category_name: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub uploaded_timestamp: u64,
}

#[derive(Deserialize)]
struct NexusFiles {
    #[serde(default)]
    files: Vec<NexusFile>,
}

#[derive(Deserialize)]
struct NexusLink {
    #[serde(rename = "URI")]
    uri: String,
}

fn nexus_get(key: &str, path: &str) -> Res<String> {
    let url = format!("{NEXUS_API}{path}");
    let resp = agent()?
        .get(&url)
        .set("apikey", key)
        .set("Application-Name", "dow4mm")
        .set("Application-Version", env!("CARGO_PKG_VERSION"))
        .call();
    match resp {
        Ok(r) => r.into_string().map_err(|e| format!("Nexus Mods: {e}")),
        Err(ureq::Error::Status(401, _)) => Err("Nexus Mods rejected the API key".into()),
        Err(ureq::Error::Status(403, _)) => Err("Nexus Mods: direct downloads need a Premium account".into()),
        Err(ureq::Error::Status(429, _)) => Err("Nexus Mods: request limit reached, try again later".into()),
        Err(e) => Err(http_error("Nexus Mods", e)),
    }
}

fn nexus_json<T: serde::de::DeserializeOwned>(key: &str, path: &str) -> Res<T> {
    serde_json::from_str(&nexus_get(key, path)?).map_err(|e| format!("Nexus Mods sent an unexpected answer: {e}"))
}

pub fn nexus_validate(key: &str) -> Res<NexusUser> {
    nexus_json(key, "/users/validate.json")
}

pub fn nexus_mod(key: &str, mod_id: u32) -> Res<NexusMod> {
    nexus_json(key, &format!("/games/{NEXUS_GAME}/mods/{mod_id}.json"))
}

/// `kind` is `trending`, `latest_added` or `latest_updated`.
pub fn nexus_list(key: &str, kind: &str) -> Res<Vec<NexusMod>> {
    nexus_json(key, &format!("/games/{NEXUS_GAME}/mods/{kind}.json"))
}

/// The newest main file of a mod, falling back to the newest file of any category.
pub fn nexus_latest_file(key: &str, mod_id: u32) -> Res<NexusFile> {
    let files: NexusFiles = nexus_json(key, &format!("/games/{NEXUS_GAME}/mods/{mod_id}/files.json"))?;
    pick_latest_file(files.files).ok_or_else(|| "this mod has no downloadable files".to_string())
}

pub fn pick_latest_file(files: Vec<NexusFile>) -> Option<NexusFile> {
    let is_main = |f: &NexusFile| f.category_name.as_deref().is_some_and(|c| c.eq_ignore_ascii_case("MAIN"));
    let newest = |it: Vec<NexusFile>| it.into_iter().max_by_key(|f| f.uploaded_timestamp);
    let mains: Vec<NexusFile> = files.iter().filter(|f| is_main(f)).cloned().collect();
    if mains.is_empty() { newest(files) } else { newest(mains) }
}

/// A time-limited direct link. Nexus only hands these to Premium accounts.
pub fn nexus_download_link(key: &str, mod_id: u32, file_id: u64) -> Res<String> {
    let links: Vec<NexusLink> = nexus_json(key, &format!("/games/{NEXUS_GAME}/mods/{mod_id}/files/{file_id}/download_link.json"))?;
    links.into_iter().next().map(|l| l.uri).ok_or_else(|| "Nexus Mods returned no download link".to_string())
}

/// `1.0`, `v1.0` and `1.0 ` are the same version.
pub fn same_version(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_start_matches(['v', 'V']).to_ascii_lowercase();
    norm(a) == norm(b)
}
