//! Switching mods on and off, removing them, and adopting ones installed by hand.
//!
//! A disabled mod's files are moved out of the game's reach into `_dow4mm/disabled/<id>/`,
//! keeping their relative paths, so switching it back on is a plain move.

use crate::paths::{self, GameInstall};
use crate::state::{ModEntry, ModKind, ModSource, Profile, State, LOADER_ID};
use crate::{loader, Res};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModStatus {
    Enabled,
    Disabled,
    /// Some of the mod's files are gone (deleted by hand or by a game repair).
    Broken { missing: usize },
}

fn store_dir(install: &GameInstall, id: &str) -> PathBuf {
    install.disabled_dir().join(id)
}

/// How far up empty folders may be removed after a file leaves `dir`:
/// never the shared `plugins` folder, never the manager's own folder, never the exe folder.
fn prune_stop(install: &GameInstall, dir: &std::path::Path) -> PathBuf {
    if dir.starts_with(install.manager_dir()) {
        install.manager_dir()
    } else if dir.starts_with(install.plugins()) {
        install.plugins()
    } else {
        install.exe_dir.clone()
    }
}

/// Where a mod's file currently lives.
fn current_path(install: &GameInstall, m: &ModEntry, rel: &str) -> PathBuf {
    if m.enabled { install.abs(rel) } else { paths::join_rel(&store_dir(install, &m.id), rel) }
}

pub fn status(install: &GameInstall, m: &ModEntry) -> ModStatus {
    let missing = m
        .files
        .iter()
        .filter(|rel| {
            let p = current_path(install, m, rel);
            // The loader's proxy DLL is renamed while mods are switched off as a whole.
            let renamed = m.kind == ModKind::Loader && rel.eq_ignore_ascii_case(loader::PROXY) && install.exe_dir.join(loader::PROXY_OFF).exists();
            !p.exists() && !renamed
        })
        .count();
    if missing > 0 {
        ModStatus::Broken { missing }
    } else if m.enabled {
        ModStatus::Enabled
    } else {
        ModStatus::Disabled
    }
}

/// Move a mod's files between the game and the disabled store. Undone in full if any move fails.
pub fn set_enabled(install: &GameInstall, state: &mut State, id: &str, enabled: bool) -> Res<()> {
    let m = state.find(id).ok_or_else(|| format!("unknown mod: {id}"))?.clone();
    if m.kind == ModKind::Loader {
        return Err("BepInEx is switched with the main mods on/off switch".into());
    }
    if m.enabled == enabled {
        return Ok(());
    }
    let store = store_dir(install, id);
    let (from, to) = if enabled { (store.clone(), install.exe_dir.clone()) } else { (install.exe_dir.clone(), store.clone()) };

    if enabled {
        for rel in &m.files {
            if paths::join_rel(&from, rel).exists() && paths::join_rel(&to, rel).exists() {
                let owner = state.owner_of(rel).map(|o| o.name.clone()).unwrap_or_else(|| "another file".into());
                return Err(format!("cannot enable \"{}\": {rel} is already taken by {owner}", m.name));
            }
        }
    }

    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut failure = None;
    for rel in &m.files {
        let (src, dst) = (paths::join_rel(&from, rel), paths::join_rel(&to, rel));
        if !src.exists() {
            continue;
        }
        let step = (|| -> std::io::Result<()> {
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            if dst.exists() {
                fs::remove_file(&dst)?; // a stale copy in the disabled store
            }
            fs::rename(&src, &dst)
        })();
        match step {
            Ok(()) => moved.push((src, dst)),
            Err(e) => {
                failure = Some(format!("cannot move {rel}: {e}"));
                break;
            }
        }
    }
    if let Some(e) = failure {
        for (src, dst) in moved.into_iter().rev() {
            let _ = fs::rename(&dst, &src);
        }
        return Err(e);
    }
    for (src, _) in &moved {
        if let Some(parent) = src.parent() {
            paths::prune_empty_dirs(parent, &prune_stop(install, parent));
        }
    }
    if let Some(entry) = state.find_mut(id) {
        entry.enabled = enabled;
    }
    Ok(())
}

/// Delete a mod's files wherever they are and forget the mod. Profiles are left alone,
/// so an update (remove + install under the same id) keeps its place in them.
pub fn remove_files(install: &GameInstall, state: &mut State, id: &str) -> Res<()> {
    let m = state.find(id).ok_or_else(|| format!("unknown mod: {id}"))?.clone();
    let store = store_dir(install, id);
    for rel in &m.files {
        for p in [install.abs(rel), paths::join_rel(&store, rel)] {
            if p.is_file() {
                fs::remove_file(&p).map_err(|e| format!("cannot delete {}: {e}", p.display()))?;
            }
            if let Some(parent) = p.parent() {
                paths::prune_empty_dirs(parent, &prune_stop(install, parent));
            }
        }
    }
    let _ = fs::remove_dir_all(&store);
    if m.kind == ModKind::Loader {
        let _ = fs::remove_file(install.exe_dir.join(loader::PROXY_OFF));
    }
    state.mods.retain(|x| x.id != id);
    Ok(())
}

/// Folders a mod fills by itself and can fill again (converted models, caches). It names them in the `manifest.json` in its own
/// plugin folder: `"generated": ["imported"]`. Only plain names count, so nothing outside of that folder is ever meant.
/// Anything else a mod has written, such as saved settings, is left alone.
fn generated_dirs(install: &GameInstall, m: &ModEntry) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for rel in &m.files {
        let parts: Vec<&str> = rel.split('/').collect();
        let own_manifest = parts.len() == 4
            && parts[0].eq_ignore_ascii_case("BepInEx")
            && parts[1].eq_ignore_ascii_case("plugins")
            && parts[3].eq_ignore_ascii_case("manifest.json");
        if !own_manifest {
            continue;
        }
        let Ok(text) = fs::read_to_string(current_path(install, m, rel)) else { continue };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        for name in manifest["generated"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                found.push(install.plugins().join(parts[2]).join(name));
            }
        }
    }
    found
}

/// Uninstall a mod for good.
pub fn uninstall(install: &GameInstall, state: &mut State, id: &str) -> Res<()> {
    let kind = state.find(id).map(|m| m.kind);
    let generated = state.find(id).map(|m| generated_dirs(install, m)).unwrap_or_default();
    for dir in generated.iter().filter(|d| d.is_dir()) {
        fs::remove_dir_all(dir).map_err(|e| format!("cannot delete {}: {e}", dir.display()))?;
    }
    remove_files(install, state, id)?;
    if kind == Some(ModKind::Loader) {
        loader::remove_generated(install);
    }
    for p in &mut state.profiles {
        p.enabled.retain(|x| x != id);
    }
    Ok(())
}

/// Start tracking mods and a loader that were installed without the manager.
/// Returns how many entries were added.
pub fn adopt_unmanaged(install: &GameInstall, state: &mut State) -> usize {
    let mut added = 0;
    let plugins = install.plugins();
    // Top-level names under plugins/ that already belong to a tracked mod, on or off.
    let owned: HashSet<String> = state
        .mods
        .iter()
        .flat_map(|m| m.files.iter())
        .filter_map(|f| f.strip_prefix("BepInEx/plugins/"))
        .filter_map(|rest| rest.split('/').next())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if let Ok(rd) = fs::read_dir(&plugins) {
        let mut tops: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        tops.sort();
        for top in tops {
            let top_name = top.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if owned.contains(&top_name.to_ascii_lowercase()) {
                continue;
            }
            let files: Vec<String> = if top.is_dir() { paths::walk_files(&top) } else { vec![top.clone()] }
                .iter()
                .filter_map(|p| paths::rel_string(&install.exe_dir, p))
                .collect();
            if files.is_empty() {
                continue;
            }
            let display = top_name.strip_suffix(".dll").unwrap_or(&top_name).to_string();
            let mut id = crate::installer::slug(&display);
            while state.find(&id).is_some() {
                id.push_str("-2");
            }
            state.mods.push(ModEntry {
                id,
                name: display,
                version: "?".into(),
                kind: ModKind::Plugin,
                source: ModSource::Manual,
                nexus_id: None,
                files,
                enabled: true,
                installed_at: crate::now_unix(),
                archive: None,
            });
            added += 1;
        }
    }
    if state.loader().is_none() && loader::state(install) != loader::LoaderState::NotInstalled {
        let mut files: Vec<String> = Vec::new();
        for name in [loader::PROXY, "doorstop_config.ini", ".doorstop_version", "changelog.txt"] {
            if install.exe_dir.join(name).is_file() || (name == loader::PROXY && install.exe_dir.join(loader::PROXY_OFF).is_file()) {
                files.push(name.to_string());
            }
        }
        for dir in [install.bepinex().join("core"), install.exe_dir.join("dotnet")] {
            files.extend(paths::walk_files(&dir).iter().filter_map(|p| paths::rel_string(&install.exe_dir, p)));
        }
        state.mods.push(ModEntry {
            id: LOADER_ID.into(),
            name: "BepInEx".into(),
            version: "?".into(),
            kind: ModKind::Loader,
            source: ModSource::Manual,
            nexus_id: None,
            files,
            enabled: true,
            installed_at: crate::now_unix(),
            archive: None,
        });
        added += 1;
    }
    if added > 0 {
        state.mods.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    }
    added
}

/// Remember which mods are on right now under `name`, replacing a profile of the same name.
pub fn snapshot_profile(state: &mut State, name: &str) {
    let enabled: Vec<String> = state.plugins().filter(|m| m.enabled).map(|m| m.id.clone()).collect();
    state.profiles.retain(|p| p.name != name);
    state.profiles.push(Profile { name: name.to_string(), enabled });
    state.profiles.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
}

/// Switch mods so that exactly the profile's set is on. Returns how many mods changed.
/// Mods that fail to switch are reported together; the rest still change.
pub fn apply_profile(install: &GameInstall, state: &mut State, name: &str) -> Res<usize> {
    let wanted: HashSet<String> = state
        .profiles
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| format!("unknown profile: {name}"))?
        .enabled
        .iter()
        .cloned()
        .collect();
    let todo: Vec<(String, bool)> = state
        .plugins()
        .filter(|m| m.enabled != wanted.contains(&m.id))
        .map(|m| (m.id.clone(), !m.enabled))
        .collect();
    let mut changed = 0;
    let mut errors = Vec::new();
    for (id, on) in todo {
        match set_enabled(install, state, &id, on) {
            Ok(()) => changed += 1,
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() { Ok(changed) } else { Err(errors.join("; ")) }
}
