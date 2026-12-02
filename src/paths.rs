//! Locating the game and naming the places inside it.

use std::fs;
use std::path::{Path, PathBuf};

pub const EXE_NAME: &str = "DawnOfWar4.exe";
pub const GAME_DIR_NAME: &str = "DawnOfWar4";
pub const STEAM_APP_ID: u32 = 2_272_360;
pub const MANAGER_DIR: &str = "_dow4mm";
const PORTABLE_CONFIG: &str = "dow4mm.json";

/// A Dawn of War IV install. `root` is the Steam folder (`.../common/DawnOfWar4`),
/// `exe_dir` is the subfolder that holds `DawnOfWar4.exe` and where BepInEx lives.
#[derive(Clone, Debug, PartialEq)]
pub struct GameInstall {
    pub root: PathBuf,
    pub exe_dir: PathBuf,
}

fn is_exe_dir(p: &Path) -> bool {
    p.join(EXE_NAME).is_file() && p.join("GameAssembly.dll").is_file()
}

impl GameInstall {
    /// Accepts the Steam folder, the exe folder, or the exe itself.
    pub fn from_any(p: &Path) -> Option<Self> {
        let p = if p.is_file() { p.parent()? } else { p };
        if is_exe_dir(p) {
            let root = p.parent().unwrap_or(p).to_path_buf();
            return Some(Self { root, exe_dir: p.to_path_buf() });
        }
        let sub = p.join(GAME_DIR_NAME);
        if is_exe_dir(&sub) {
            return Some(Self { root: p.to_path_buf(), exe_dir: sub });
        }
        None
    }

    pub fn bepinex(&self) -> PathBuf {
        self.exe_dir.join("BepInEx")
    }
    pub fn plugins(&self) -> PathBuf {
        self.bepinex().join("plugins")
    }
    pub fn manager_dir(&self) -> PathBuf {
        self.exe_dir.join(MANAGER_DIR)
    }
    pub fn disabled_dir(&self) -> PathBuf {
        self.manager_dir().join("disabled")
    }
    pub fn downloads_dir(&self) -> PathBuf {
        self.manager_dir().join("downloads")
    }
    pub fn state_file(&self) -> PathBuf {
        self.manager_dir().join("state.json")
    }

    /// Absolute path of a `/`-separated path relative to the exe folder.
    pub fn abs(&self, rel: &str) -> PathBuf {
        join_rel(&self.exe_dir, rel)
    }

    /// First line of `version.txt`, e.g. `6968.118629.2026-12-01T13-42-22`.
    pub fn game_version(&self) -> Option<String> {
        let text = fs::read_to_string(self.root.join("version.txt")).ok()?;
        text.lines().next().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
    }

    /// The game maps its exe and GameAssembly.dll as images, so Windows refuses to open
    /// them for writing while it runs (sharing violation). Nothing is written by this check.
    pub fn is_game_running(&self) -> bool {
        [EXE_NAME, "GameAssembly.dll"].iter().any(|name| {
            match fs::OpenOptions::new().write(true).open(self.exe_dir.join(name)) {
                Err(e) => e.raw_os_error() == Some(32),
                Ok(_) => false,
            }
        })
    }
}

pub fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for c in rel.split('/').filter(|c| !c.is_empty()) {
        p.push(c);
    }
    p
}

/// `/`-separated path of `p` relative to `base`.
pub fn rel_string(base: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(base).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

/// Every file under `dir`, recursively. A missing folder is an empty list.
pub fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Remove `dir` and its parents while they are empty, never going above `stop`.
pub fn prune_empty_dirs(dir: &Path, stop: &Path) {
    let mut cur = dir.to_path_buf();
    while cur.starts_with(stop) && cur != stop {
        if fs::remove_dir(&cur).is_err() {
            break;
        }
        if !cur.pop() {
            break;
        }
    }
}

fn portable_config_path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join(PORTABLE_CONFIG))
}

/// Game path the player typed in by hand, kept next to the manager's exe.
pub fn read_portable_game_path() -> Option<PathBuf> {
    let text = fs::read_to_string(portable_config_path()?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(PathBuf::from(v.get("game_path")?.as_str()?))
}

pub fn write_portable_game_path(path: &Path) -> crate::Res<()> {
    let file = portable_config_path().ok_or("cannot locate the manager's own folder")?;
    let body = serde_json::json!({ "game_path": path.to_string_lossy() });
    fs::write(&file, serde_json::to_string_pretty(&body).unwrap_or_default())
        .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// Find the game without asking: next to the manager, the saved path, Steam libraries, common folders.
pub fn detect() -> Option<GameInstall> {
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        for _ in 0..4 {
            let Some(dir) = cur else { break };
            if let Some(g) = GameInstall::from_any(dir) {
                return Some(g);
            }
            cur = dir.parent();
        }
    }
    if let Some(g) = read_portable_game_path().and_then(|p| GameInstall::from_any(&p)) {
        return Some(g);
    }
    for lib in steam_libraries() {
        let candidate = lib.join("steamapps").join("common").join(GAME_DIR_NAME);
        if let Some(g) = GameInstall::from_any(&candidate) {
            return Some(g);
        }
    }
    None
}

/// Steam library roots: from the registry (read-only), `libraryfolders.vdf`, and usual locations.
pub fn steam_libraries() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = steam_roots_from_registry();
    for drive in b'C'..=b'Z' {
        let d = format!("{}:\\", drive as char);
        for tail in ["Program Files (x86)\\Steam", "Program Files\\Steam", "Steam", "SteamLibrary", "Games\\Steam", "Games\\SteamLibrary"] {
            roots.push(PathBuf::from(&d).join(tail));
        }
    }
    let mut libs: Vec<PathBuf> = Vec::new();
    for root in roots {
        if !root.join("steamapps").is_dir() {
            continue;
        }
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        let mut found = vec![root];
        if let Ok(text) = fs::read_to_string(vdf) {
            found.extend(parse_library_paths(&text));
        }
        for lib in found {
            if !libs.iter().any(|l| l == &lib) {
                libs.push(lib);
            }
        }
    }
    libs
}

/// Pull every `"path" "..."` value out of Steam's `libraryfolders.vdf`.
pub fn parse_library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let quoted: Vec<&str> = line.split('"').collect();
        // `"path"<tabs>"D:\\SteamLibrary"` splits into ["", "path", "\t\t", "D:\\\\SteamLibrary", ""]
        if quoted.len() >= 4 && quoted[1].eq_ignore_ascii_case("path") {
            out.push(PathBuf::from(quoted[3].replace("\\\\", "\\")));
        }
    }
    out
}

#[cfg(windows)]
fn steam_roots_from_registry() -> Vec<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;
    let mut out = Vec::new();
    let lookups = [
        (HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Valve\\Steam", "InstallPath"),
    ];
    for (hive, key, value) in lookups {
        if let Ok(k) = RegKey::predef(hive).open_subkey_with_flags(key, KEY_READ) {
            if let Ok(path) = k.get_value::<String, _>(value) {
                out.push(PathBuf::from(path.replace('/', "\\")));
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn steam_roots_from_registry() -> Vec<PathBuf> {
    Vec::new()
}

/// `ru`, `en`, ... from the Windows user locale (read-only registry lookup).
#[cfg(windows)]
pub fn system_language() -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Control Panel\\International", KEY_READ)
        .ok()?;
    let name: String = key.get_value("LocaleName").ok()?;
    Some(name.split('-').next()?.to_ascii_lowercase())
}

#[cfg(not(windows))]
pub fn system_language() -> Option<String> {
    std::env::var("LANG").ok().map(|l| l.chars().take(2).collect::<String>().to_ascii_lowercase())
}
