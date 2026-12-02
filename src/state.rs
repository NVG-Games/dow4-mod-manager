//! What the manager remembers, stored as `_dow4mm/state.json` inside the game folder.

use crate::paths::GameInstall;
use crate::Res;
use serde::{Deserialize, Serialize};
use std::fs;

pub const LOADER_ID: &str = "bepinex";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModKind {
    /// An ordinary mod under `BepInEx/`.
    Plugin,
    /// BepInEx itself (`winhttp.dll`, `BepInEx/core`, `dotnet`).
    Loader,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModSource {
    /// Installed from an archive the player dropped in.
    Local,
    /// Found already sitting in the plugins folder.
    Manual,
    /// Installed from the mod catalog.
    Catalog { catalog_id: String },
    /// Downloaded through the Nexus Mods API.
    Nexus,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ModEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: ModKind,
    pub source: ModSource,
    #[serde(default)]
    pub nexus_id: Option<u32>,
    /// Paths relative to the exe folder, `/`-separated.
    pub files: Vec<String>,
    pub enabled: bool,
    #[serde(default)]
    pub installed_at: u64,
    #[serde(default)]
    pub archive: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Profile {
    pub name: String,
    /// Ids of the mods that are switched on in this profile.
    pub enabled: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct State {
    pub schema: u32,
    pub lang: Option<String>,
    pub last_game_version: Option<String>,
    pub catalog_url: Option<String>,
    /// The player's personal Nexus Mods key. Plain text: a portable tool has no safer place.
    pub nexus_api_key: Option<String>,
    pub mods: Vec<ModEntry>,
    pub profiles: Vec<Profile>,
}

impl State {
    /// A missing file is a fresh state. A corrupt one is set aside as `state.json.bad`, not deleted.
    pub fn load(install: &GameInstall) -> State {
        let file = install.state_file();
        let Ok(text) = fs::read_to_string(&file) else {
            return State::default();
        };
        match serde_json::from_str(&text) {
            Ok(state) => state,
            Err(_) => {
                let _ = fs::rename(&file, file.with_extension("json.bad"));
                State::default()
            }
        }
    }

    /// Written to a temporary file first so a crash cannot leave half a state behind.
    pub fn save(&self, install: &GameInstall) -> Res<()> {
        let dir = install.manager_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let text = serde_json::to_string_pretty(self).map_err(|e| format!("cannot encode state: {e}"))?;
        let tmp = dir.join("state.json.tmp");
        fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, install.state_file()).map_err(|e| format!("cannot replace state.json: {e}"))
    }

    pub fn find(&self, id: &str) -> Option<&ModEntry> {
        self.mods.iter().find(|m| m.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut ModEntry> {
        self.mods.iter_mut().find(|m| m.id == id)
    }

    pub fn loader(&self) -> Option<&ModEntry> {
        self.mods.iter().find(|m| m.kind == ModKind::Loader)
    }

    pub fn plugins(&self) -> impl Iterator<Item = &ModEntry> {
        self.mods.iter().filter(|m| m.kind == ModKind::Plugin)
    }

    /// The enabled mod that owns a file currently in place, if any.
    pub fn owner_of(&self, rel: &str) -> Option<&ModEntry> {
        self.mods
            .iter()
            .find(|m| m.enabled && m.files.iter().any(|f| f.eq_ignore_ascii_case(rel)))
    }
}
