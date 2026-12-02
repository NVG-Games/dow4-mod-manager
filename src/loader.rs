//! BepInEx itself: is it there, is it on, is it healthy, and how to take it all away.
//!
//! The game only loads mods when `winhttp.dll` sits next to its exe. Renaming that one file
//! to `winhttp.dll.off` gives an untouched game without removing anything: that is the
//! "no mods" switch used before multiplayer.

use crate::paths::GameInstall;
use crate::state::State;
use crate::Res;
use std::fs;
use std::io::{Read, Seek, SeekFrom};

pub const PROXY: &str = "winhttp.dll";
pub const PROXY_OFF: &str = "winhttp.dll.off";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderState {
    NotInstalled,
    /// Mods load when the game starts.
    Active,
    /// BepInEx is in place but switched off: the game runs unmodified.
    Off,
}

pub fn state(install: &GameInstall) -> LoaderState {
    let core = install.bepinex().join("core").is_dir();
    if install.exe_dir.join(PROXY).is_file() && core {
        LoaderState::Active
    } else if install.exe_dir.join(PROXY_OFF).is_file() && core {
        LoaderState::Off
    } else {
        LoaderState::NotInstalled
    }
}

/// Turn all mods on or off at once by renaming the proxy DLL.
pub fn set_active(install: &GameInstall, active: bool) -> Res<()> {
    let (on, off) = (install.exe_dir.join(PROXY), install.exe_dir.join(PROXY_OFF));
    let (from, to) = if active { (&off, &on) } else { (&on, &off) };
    match state(install) {
        LoaderState::NotInstalled => Err("BepInEx is not installed".into()),
        LoaderState::Active if active => Ok(()),
        LoaderState::Off if !active => Ok(()),
        _ => {
            if to.exists() {
                fs::remove_file(to).map_err(|e| format!("cannot replace {}: {e}", to.display()))?;
            }
            fs::rename(from, to).map_err(|e| format!("cannot rename {}: {e}", from.display()))
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Health {
    /// `None` until BepInEx has written its config.
    pub unity_log_listening_off: Option<bool>,
    /// A log from an earlier launch exists.
    pub has_log: bool,
    /// The last launch got as far as loading plugins.
    pub chainloader_ok: bool,
    /// The last launch failed to read the game's code: the patched LibCpp2IL.dll is missing.
    pub metadata_error: bool,
    /// BepInEx has generated its interop assemblies for this game version.
    pub interop_ready: bool,
}

fn cfg_path(install: &GameInstall) -> std::path::PathBuf {
    install.bepinex().join("config").join("BepInEx.cfg")
}

fn log_path(install: &GameInstall) -> std::path::PathBuf {
    install.bepinex().join("LogOutput.log")
}

fn read_unity_log_listening(cfg: &str) -> Option<bool> {
    cfg.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() != "UnityLogListening" {
            return None;
        }
        Some(value.trim().eq_ignore_ascii_case("true"))
    })
}

pub fn health(install: &GameInstall) -> Health {
    let cfg = fs::read_to_string(cfg_path(install)).ok();
    let log = read_log_tail(install, 4 * 1024 * 1024).unwrap_or_default();
    Health {
        unity_log_listening_off: cfg.as_deref().and_then(read_unity_log_listening).map(|on| !on),
        has_log: !log.is_empty(),
        chainloader_ok: log.contains("Chainloader startup complete"),
        metadata_error: log.contains("Failed to find code registration"),
        interop_ready: fs::read_dir(install.bepinex().join("interop")).map(|mut d| d.next().is_some()).unwrap_or(false),
    }
}

/// Dawn of War IV crashes at startup while BepInEx forwards Unity's log, so this must be off.
/// Returns true when the config had to be changed.
pub fn ensure_unity_log_listening_off(install: &GameInstall) -> Res<bool> {
    let path = cfg_path(install);
    let text = fs::read_to_string(&path).unwrap_or_default();
    let new_text = match read_unity_log_listening(&text) {
        Some(false) => return Ok(false),
        Some(true) => text
            .lines()
            .map(|line| match line.split_once('=') {
                Some((key, _)) if key.trim() == "UnityLogListening" => "UnityLogListening = false".to_string(),
                _ => line.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\r\n"),
        // BepInEx fills in every other setting on its next start.
        None => format!("{text}{}[Logging]\r\n\r\nUnityLogListening = false\r\n", if text.is_empty() { "" } else { "\r\n" }),
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    fs::write(&path, new_text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(true)
}

/// The last `max_bytes` of BepInEx's log from the previous launch.
pub fn read_log_tail(install: &GameInstall, max_bytes: u64) -> Option<String> {
    let mut file = fs::File::open(log_path(install)).ok()?;
    let len = file.metadata().ok()?.len();
    if len > max_bytes {
        file.seek(SeekFrom::Start(len - max_bytes)).ok()?;
    }
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Files BepInEx creates by itself while running; safe to delete, it rebuilds them.
pub fn remove_generated(install: &GameInstall) {
    let bep = install.bepinex();
    for dir in ["interop", "unity-libs", "cache"] {
        let _ = fs::remove_dir_all(bep.join(dir));
    }
    for file in ["LogOutput.log", "ErrorLog.log"] {
        let _ = fs::remove_file(bep.join(file));
    }
    crate::paths::prune_empty_dirs(&bep, &install.exe_dir);
}

/// Return the game folder to how Steam installed it: no mods, no BepInEx, no manager data.
pub fn purge_all(install: &GameInstall, state: &mut State) -> Res<()> {
    let mut errors = Vec::new();
    for dir in [install.bepinex(), install.exe_dir.join("dotnet"), install.manager_dir()] {
        if dir.exists() {
            if let Err(e) = fs::remove_dir_all(&dir) {
                errors.push(format!("{}: {e}", dir.display()));
            }
        }
    }
    for file in [PROXY, PROXY_OFF, "doorstop_config.ini", ".doorstop_version", "changelog.txt"] {
        let p = install.exe_dir.join(file);
        if p.exists() {
            if let Err(e) = fs::remove_file(&p) {
                errors.push(format!("{}: {e}", p.display()));
            }
        }
    }
    // Keep the language; forget everything else, including the Nexus key.
    *state = State { lang: state.lang.clone(), ..State::default() };
    if errors.is_empty() { Ok(()) } else { Err(format!("could not delete: {}", errors.join("; "))) }
}
