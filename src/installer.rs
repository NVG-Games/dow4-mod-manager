//! Installing a mod from a `.zip` or `.7z` archive.
//!
//! Mod archives come in three shapes, and each is mapped onto the game's exe folder:
//!   1. with a `BepInEx/` folder (maybe under one extra top folder)  -> copied as-is
//!   2. starting at `plugins/`, `patchers/`, `config/` or `core/`       -> placed under `BepInEx/`
//!   3. loose files                                                     -> `BepInEx/plugins/<Mod name>/`
//! Nothing is ever written outside `BepInEx/`, except the loader's own files (`winhttp.dll`, `dotnet/`...).

use crate::paths::GameInstall;
use crate::state::{ModEntry, ModKind, ModSource, State, LOADER_ID};
use crate::{loader, mods, Res};
use std::fs;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

/// Loader files that live next to the game's exe instead of under `BepInEx/`.
const LOADER_ROOT_FILES: [&str; 4] = ["winhttp.dll", "doorstop_config.ini", ".doorstop_version", "changelog.txt"];
const BEPINEX_SUBDIRS: [&str; 4] = ["plugins", "patchers", "config", "core"];

#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveMeta {
    pub name: String,
    pub version: String,
    pub nexus_id: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedFile {
    /// Index of the entry inside the archive.
    pub index: usize,
    /// Destination relative to the exe folder, `/`-separated.
    pub rel: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub kind: ModKind,
    pub files: Vec<PlannedFile>,
    /// Archive entries that are not installed (readmes next to `BepInEx/`, macOS junk...).
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct InstallOptions {
    pub name: Option<String>,
    pub version: Option<String>,
    pub nexus_id: Option<u32>,
    pub source: ModSource,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self { name: None, version: None, nexus_id: None, source: ModSource::Local }
    }
}

#[derive(Clone, Debug)]
pub struct InstallReport {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: ModKind,
    pub written: usize,
    pub skipped: Vec<String>,
    /// True when an earlier version of the same mod was replaced.
    pub updated: bool,
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn looks_like_version(s: &str) -> bool {
    let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
    s.starts_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// Name, version and Nexus id guessed from an archive's file name.
///
/// Nexus names its downloads `<name>-<mod id>-<version with dashes>-<unix time>.zip`.
pub fn meta_from_filename(file_name: &str) -> ArchiveMeta {
    let stem = match file_name.rsplit_once('.') {
        Some((s, ext)) if ext.len() <= 4 => s,
        _ => file_name,
    };
    let parts: Vec<&str> = stem.split('-').collect();
    let n = parts.len();
    if n >= 4 && all_digits(parts[n - 1]) && parts[n - 1].len() >= 9 {
        if let Some(i) = (1..n - 1).find(|&i| all_digits(parts[i])) {
            let name = parts[..i].join("-").trim().to_string();
            let version = parts[i + 1..n - 1].join(".");
            if !name.is_empty() {
                return ArchiveMeta {
                    name,
                    version: if version.is_empty() { "?".into() } else { version },
                    nexus_id: parts[i].parse().ok(),
                };
            }
        }
    }
    // `Zoom Out v1.2`, `ZoomOut_1.2.0`, `zoom-out-1.2`
    if let Some(pos) = stem.rfind([' ', '_', '-']) {
        let (head, tail) = (stem[..pos].trim(), &stem[pos + 1..]);
        if looks_like_version(tail) && !head.is_empty() {
            return ArchiveMeta {
                name: head.to_string(),
                version: tail.trim_start_matches(['v', 'V']).to_string(),
                nexus_id: None,
            };
        }
    }
    ArchiveMeta { name: stem.trim().to_string(), version: "?".into(), nexus_id: None }
}

/// "be.793-r1" from "BepInEx-DoW4-be.793-r1.zip", "be.793" from a stock "...-6.0.0-be.793+dbc82f0.zip".
pub fn loader_version_from_name(file_name: &str) -> Option<String> {
    let lower = file_name.to_ascii_lowercase();
    let start = lower.find("be.")?;
    let rest = &lower[start + 3..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let after = &rest[digits.len()..];
    let revision: String = after.strip_prefix("-r").map(|r| r.chars().take_while(|c| c.is_ascii_digit()).collect()).unwrap_or_default();
    Some(if revision.is_empty() { format!("be.{digits}") } else { format!("be.{digits}-r{revision}") })
}

/// Lower-case id made of letters, digits and dashes.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "mod".into() } else { out }
}

/// A name that is safe to use as a folder under `BepInEx/plugins`.
pub fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() { "Mod".into() } else { cleaned }
}

fn is_junk(parts: &[String]) -> bool {
    parts.iter().any(|p| p == "__MACOSX")
        || parts.last().is_some_and(|f| f == ".DS_Store" || f.eq_ignore_ascii_case("Thumbs.db") || f.eq_ignore_ascii_case("desktop.ini"))
}

/// Shortest folder prefix under which a directory named like one of `names` appears.
fn anchor_prefix(entries: &[(usize, Vec<String>)], names: &[&str]) -> Option<usize> {
    entries
        .iter()
        .filter_map(|(_, parts)| {
            let dirs = &parts[..parts.len() - 1];
            dirs.iter().position(|d| names.iter().any(|n| d.eq_ignore_ascii_case(n)))
        })
        .min()
}

/// Decide where every archive entry goes. Pure: touches neither the archive nor the disk.
pub fn plan_entries(entries: &[(usize, Vec<String>)], mod_folder: &str) -> Plan {
    let mut skipped = Vec::new();
    let entries: Vec<(usize, Vec<String>)> = entries
        .iter()
        .filter(|(_, parts)| !parts.is_empty())
        .filter(|(_, parts)| {
            let junk = is_junk(parts);
            if junk {
                skipped.push(parts.join("/"));
            }
            !junk
        })
        .cloned()
        .collect();
    let mut files = Vec::new();

    if let Some(depth) = anchor_prefix(&entries, &["BepInEx"]) {
        // Shape 1. The prefix is whatever sits above the first BepInEx folder.
        let prefix: Vec<String> = entries
            .iter()
            .find(|(_, p)| p.len() > depth + 1 && p[depth].eq_ignore_ascii_case("BepInEx"))
            .map(|(_, p)| p[..depth].to_vec())
            .unwrap_or_default();
        let under_prefix = |p: &[String]| p.len() > depth && p[..depth] == prefix[..];
        let has = |want: &str| {
            entries.iter().any(|(_, p)| under_prefix(p) && p[depth..].join("/").eq_ignore_ascii_case(want))
        };
        let has_core = entries.iter().any(|(_, p)| {
            under_prefix(p) && p.len() > depth + 2 && p[depth].eq_ignore_ascii_case("BepInEx") && p[depth + 1].eq_ignore_ascii_case("core")
        });
        let kind = if has("winhttp.dll") && has_core { ModKind::Loader } else { ModKind::Plugin };
        for (index, parts) in &entries {
            if !under_prefix(parts) {
                skipped.push(parts.join("/"));
                continue;
            }
            let mut rest: Vec<String> = parts[depth..].to_vec();
            let top = rest[0].to_ascii_lowercase();
            let allowed = if rest.len() == 1 {
                kind == ModKind::Loader && LOADER_ROOT_FILES.iter().any(|f| f.eq_ignore_ascii_case(&rest[0]))
            } else {
                top == "bepinex" || (kind == ModKind::Loader && top == "dotnet")
            };
            if !allowed {
                skipped.push(parts.join("/"));
                continue;
            }
            if top == "bepinex" {
                rest[0] = "BepInEx".into();
            }
            files.push(PlannedFile { index: *index, rel: rest.join("/") });
        }
        return Plan { kind, files, skipped };
    }

    if let Some(depth) = anchor_prefix(&entries, &BEPINEX_SUBDIRS) {
        // Shape 2. Everything from `plugins/` (or its siblings) down goes under BepInEx.
        for (index, parts) in &entries {
            let anchored = parts.len() > depth + 1 && BEPINEX_SUBDIRS.iter().any(|n| parts[depth].eq_ignore_ascii_case(n));
            if !anchored {
                skipped.push(parts.join("/"));
                continue;
            }
            let mut rest: Vec<String> = parts[depth..].to_vec();
            rest[0] = rest[0].to_ascii_lowercase();
            files.push(PlannedFile { index: *index, rel: format!("BepInEx/{}", rest.join("/")) });
        }
        return Plan { kind: ModKind::Plugin, files, skipped };
    }

    // Shape 3. Loose files get their own folder; a single wrapping folder supplies its name.
    let wrapped = entries.len() > 0
        && entries.iter().all(|(_, p)| p.len() > 1 && p[0] == entries[0].1[0]);
    let (folder, strip) = if wrapped { (folder_name(&entries[0].1[0]), 1) } else { (folder_name(mod_folder), 0) };
    for (index, parts) in &entries {
        files.push(PlannedFile { index: *index, rel: format!("BepInEx/plugins/{}/{}", folder, parts[strip..].join("/")) });
    }
    Plan { kind: ModKind::Plugin, files, skipped }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Zip,
    SevenZ,
}

fn format_of(archive: &Path) -> Option<Format> {
    let ext = archive.extension()?.to_string_lossy().to_ascii_lowercase();
    match ext.as_str() {
        "zip" => Some(Format::Zip),
        "7z" => Some(Format::SevenZ),
        _ => None,
    }
}

/// Path components of an archive entry, refusing any name that could land outside the target folder.
fn safe_components(name: &str) -> Res<Vec<String>> {
    let unsafe_path = || format!("the archive has an unsafe path: {name}");
    if name.starts_with(['/', '\\']) {
        return Err(unsafe_path());
    }
    let parts: Vec<String> = name
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .map(str::to_string)
        .collect();
    if parts.iter().any(|p| p == ".." || p.contains(':')) {
        return Err(unsafe_path());
    }
    Ok(parts)
}

/// Every file in the archive as (name inside the archive, path components).
fn list_entries(archive: &Path, format: Format, file_name: &str) -> Res<Vec<(String, Vec<String>)>> {
    let mut names: Vec<String> = Vec::new();
    match format {
        Format::Zip => {
            let handle = fs::File::open(archive).map_err(|e| format!("cannot open {}: {e}", archive.display()))?;
            let mut zip = zip::ZipArchive::new(io::BufReader::new(handle)).map_err(|e| format!("{file_name} is not a valid zip: {e}"))?;
            for i in 0..zip.len() {
                let file = zip.by_index(i).map_err(|e| format!("cannot read the archive: {e}"))?;
                if !file.is_dir() {
                    names.push(file.name().to_string());
                }
            }
        }
        Format::SevenZ => {
            let reader = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty())
                .map_err(|e| format!("{file_name} cannot be opened as 7z (damaged or password-protected): {e}"))?;
            names.extend(reader.archive().files.iter().filter(|f| !f.is_directory()).map(|f| f.name().to_string()));
        }
    }
    names.into_iter().map(|name| Ok((name.clone(), safe_components(&name)?))).collect()
}

fn write_entry(source: &mut dyn io::Read, rel: &str, target: &Path, written: &mut Vec<String>) -> Res<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut out = fs::File::create(target).map_err(|e| format!("cannot write {}: {e}", target.display()))?;
    written.push(rel.to_string());
    io::copy(source, &mut out).map_err(|e| format!("cannot unpack {rel}: {e}"))?;
    Ok(())
}

/// Unpack the wanted entries (name inside the archive -> destination). Every file that gets
/// created is recorded in `written`, also when the call fails, so the caller can undo it.
fn extract(archive: &Path, format: Format, wanted: &HashMap<String, (String, PathBuf)>, written: &mut Vec<String>) -> Res<()> {
    match format {
        Format::Zip => {
            let handle = fs::File::open(archive).map_err(|e| format!("cannot open {}: {e}", archive.display()))?;
            let mut zip = zip::ZipArchive::new(io::BufReader::new(handle)).map_err(|e| format!("not a valid zip: {e}"))?;
            for i in 0..zip.len() {
                let mut entry = zip.by_index(i).map_err(|e| format!("cannot read the archive: {e}"))?;
                let Some((rel, target)) = wanted.get(entry.name()) else { continue };
                write_entry(&mut entry, rel, target, written)?;
            }
            Ok(())
        }
        Format::SevenZ => {
            let mut reader = sevenz_rust2::ArchiveReader::open(archive, sevenz_rust2::Password::empty())
                .map_err(|e| format!("cannot open the 7z archive: {e}"))?;
            // A 7z is unpacked front to back; a failure is remembered and the rest is skipped.
            let mut failure: Option<String> = None;
            reader
                .for_each_entries(|entry, source| {
                    if failure.is_some() {
                        return Ok(false);
                    }
                    if let Some((rel, target)) = wanted.get(entry.name()) {
                        if let Err(e) = write_entry(source, rel, target, written) {
                            failure = Some(e);
                            return Ok(false);
                        }
                    }
                    Ok(true)
                })
                .map_err(|e| format!("cannot unpack the 7z archive: {e}"))?;
            if let Some(e) = failure {
                return Err(e);
            }
            // Empty files carry no data stream, so the loop above never sees them.
            for (rel, target) in wanted.values() {
                if !written.contains(rel) {
                    write_entry(&mut io::empty(), rel, target, written)?;
                }
            }
            Ok(())
        }
    }
}

/// Install (or update) a mod from a `.zip` or `.7z` archive. The caller saves the state afterwards.
pub fn install_archive(install: &GameInstall, state: &mut State, archive: &Path, opts: InstallOptions) -> Res<InstallReport> {
    let file_name = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(format) = format_of(archive) else {
        return Err(format!("{file_name}: only .zip and .7z archives are supported. Unpack it and zip the contents."));
    };
    let listed = list_entries(archive, format, &file_name)?;
    let entries: Vec<(usize, Vec<String>)> = listed.iter().enumerate().map(|(i, (_, parts))| (i, parts.clone())).collect();

    let guessed = meta_from_filename(&file_name);
    let name = opts.name.clone().unwrap_or(guessed.name);
    let mut version = opts.version.clone().unwrap_or(guessed.version);
    let nexus_id = opts.nexus_id.or(guessed.nexus_id);

    let plan = plan_entries(&entries, &name);
    // BepInEx archives carry their build in the name ("...-be.793-r1.zip"); plugins are never guessed this way.
    if version == "?" && plan.kind == ModKind::Loader {
        if let Some(v) = loader_version_from_name(&file_name) {
            version = v;
        }
    }
    if plan.files.is_empty() {
        return Err(format!("{file_name}: nothing in this archive looks like a mod"));
    }
    let (id, name) = match plan.kind {
        ModKind::Loader => (LOADER_ID.to_string(), "BepInEx".to_string()),
        ModKind::Plugin => (nexus_id.map(|n| format!("nexus-{n}")).unwrap_or_else(|| slug(&name)), name),
    };

    // An earlier copy of the same mod is replaced, keeping its on/off switch.
    let previous = state
        .mods
        .iter()
        .find(|m| m.id == id || (nexus_id.is_some() && m.nexus_id == nexus_id && m.kind == plan.kind))
        .map(|m| (m.id.clone(), m.enabled));

    for planned in &plan.files {
        if let Some(owner) = state.owner_of(&planned.rel) {
            let same = previous.as_ref().is_some_and(|(pid, _)| pid == &owner.id);
            if !same {
                return Err(format!("{} would overwrite {} from \"{}\". Remove or disable that mod first.", name, planned.rel, owner.name));
            }
        }
    }
    let updated = previous.is_some();
    let was_enabled = previous.as_ref().map(|(_, e)| *e).unwrap_or(true);
    if let Some((pid, _)) = &previous {
        mods::remove_files(install, state, pid)?;
    }

    let mut wanted: HashMap<String, (String, PathBuf)> = HashMap::new();
    for planned in &plan.files {
        let target = install.abs(&planned.rel);
        let is_config = planned.rel.to_ascii_lowercase().starts_with("bepinex/config/");
        if is_config && target.exists() {
            continue; // the player's settings win over the archive's defaults
        }
        wanted.insert(listed[planned.index].0.clone(), (planned.rel.clone(), target));
    }
    let mut written: Vec<String> = Vec::new();
    if let Err(e) = extract(archive, format, &wanted, &mut written) {
        for rel in &written {
            let p = install.abs(rel);
            let _ = fs::remove_file(&p);
            if let Some(parent) = p.parent() {
                crate::paths::prune_empty_dirs(parent, &install.exe_dir);
            }
        }
        return Err(e);
    }
    written.sort();

    let entry = ModEntry {
        id: id.clone(),
        name: name.clone(),
        version: version.clone(),
        kind: plan.kind,
        source: opts.source,
        nexus_id,
        files: written.clone(),
        enabled: true,
        installed_at: crate::now_unix(),
        archive: Some(file_name),
    };
    state.mods.push(entry);
    state.mods.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    match plan.kind {
        ModKind::Loader => {
            // A fresh winhttp.dll means the loader is on; drop a stale "off" copy and apply the DoW4 fix.
            let _ = fs::remove_file(install.exe_dir.join(loader::PROXY_OFF));
            loader::ensure_unity_log_listening_off(install)?;
        }
        ModKind::Plugin if !was_enabled => mods::set_enabled(install, state, &id, false)?,
        ModKind::Plugin => {}
    }
    Ok(InstallReport { id, name, version, kind: plan.kind, written: written.len(), skipped: plan.skipped, updated })
}
