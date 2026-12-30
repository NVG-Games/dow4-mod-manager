//! End-to-end tests of the core against a throwaway copy of the game's folder layout.

use dow4mm::installer::{self, InstallOptions};
use dow4mm::loader::{self, LoaderState};
use dow4mm::mods::{self, ModStatus};
use dow4mm::paths::GameInstall;
use dow4mm::state::{ModKind, ModSource, State};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// A fake install: `<tmp>/DawnOfWar4/{version.txt, DawnOfWar4/{DawnOfWar4.exe, GameAssembly.dll}}`.
struct Sandbox {
    base: PathBuf,
    install: GameInstall,
}

impl Sandbox {
    fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("dow4mm-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("DawnOfWar4");
        let exe_dir = root.join("DawnOfWar4");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::write(exe_dir.join("DawnOfWar4.exe"), b"MZ").unwrap();
        fs::write(exe_dir.join("GameAssembly.dll"), b"MZ").unwrap();
        fs::write(root.join("version.txt"), "6968.118629.2026-12-01T13-42-22\n2026_11_delivery_release\n").unwrap();
        let install = GameInstall::from_any(&root).expect("sandbox should look like the game");
        Self { base, install }
    }

    fn zip(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let path = self.base.join(name);
        let mut w = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (entry, body) in files {
            w.start_file(*entry, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(body.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        path
    }

    fn has(&self, rel: &str) -> bool {
        self.install.abs(rel).is_file()
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.install.abs(rel)).unwrap()
    }

    fn bepinex_pack(&self) -> PathBuf {
        self.zip(
            "BepInEx Pack-2-1-1764525600.zip",
            &[
                ("winhttp.dll", "proxy"),
                ("doorstop_config.ini", "[General]"),
                (".doorstop_version", "4.3.0"),
                ("changelog.txt", "be.793"),
                ("BepInEx/core/BepInEx.Core.dll", "core"),
                ("BepInEx/core/LibCpp2IL.dll", "patched"),
                ("BepInEx/config/BepInEx.cfg", "[Logging]\r\n\r\nUnityLogListening = false\r\n"),
                ("dotnet/coreclr.dll", "clr"),
                ("README.txt", "read me"),
            ],
        )
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn install(sb: &Sandbox, state: &mut State, zip: &Path) -> installer::InstallReport {
    installer::install_archive(&sb.install, state, zip, InstallOptions::default()).expect("install should succeed")
}

#[test]
fn finds_the_game_from_root_exe_dir_or_exe() {
    let sb = Sandbox::new();
    let root = sb.install.root.clone();
    assert_eq!(GameInstall::from_any(&root), Some(sb.install.clone()));
    assert_eq!(GameInstall::from_any(&sb.install.exe_dir), Some(sb.install.clone()));
    assert_eq!(GameInstall::from_any(&sb.install.exe_dir.join("DawnOfWar4.exe")), Some(sb.install.clone()));
    assert_eq!(GameInstall::from_any(&sb.base), None);
    assert_eq!(sb.install.game_version().as_deref(), Some("6968.118629.2026-12-01T13-42-22"));
    assert!(!sb.install.is_game_running());
}

#[test]
fn reads_nexus_file_names() {
    let m = installer::meta_from_filename("Zoom Out-12-1-0-2-1764600000.zip");
    assert_eq!((m.name.as_str(), m.version.as_str(), m.nexus_id), ("Zoom Out", "1.0.2", Some(12)));
    let m = installer::meta_from_filename("Tactical Pause v1.3.zip");
    assert_eq!((m.name.as_str(), m.version.as_str(), m.nexus_id), ("Tactical Pause", "1.3", None));
    let m = installer::meta_from_filename("my-cool-mod.zip");
    assert_eq!((m.name.as_str(), m.version.as_str(), m.nexus_id), ("my-cool-mod", "?", None));
    assert_eq!(installer::slug("Zoom Out!! (v2)"), "zoom-out-v2");
}

#[test]
fn loose_dll_goes_into_its_own_plugin_folder() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let zip = sb.zip("Zoom Out-12-1-0-1764600000.zip", &[("ZoomOut.dll", "dll"), ("readme.txt", "hi")]);
    let report = install(&sb, &mut state, &zip);
    assert_eq!(report.id, "nexus-12");
    assert_eq!(report.version, "1.0");
    assert!(sb.has("BepInEx/plugins/Zoom Out/ZoomOut.dll"));
    assert!(sb.has("BepInEx/plugins/Zoom Out/readme.txt"));
    assert_eq!(state.find("nexus-12").unwrap().nexus_id, Some(12));
}

#[test]
fn wrapped_bepinex_layout_is_unwrapped_and_stray_files_are_skipped() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let zip = sb.zip(
        "pause.zip",
        &[
            ("TacticalPause/BepInEx/plugins/TacticalPause/TacticalPause.dll", "dll"),
            ("TacticalPause/BepInEx/config/pause.cfg", "key = F5"),
            ("TacticalPause/README.md", "docs"),
            ("__MACOSX/._junk", "x"),
        ],
    );
    let report = install(&sb, &mut state, &zip);
    assert_eq!(report.kind, ModKind::Plugin);
    assert!(sb.has("BepInEx/plugins/TacticalPause/TacticalPause.dll"));
    assert!(sb.has("BepInEx/config/pause.cfg"));
    assert!(!sb.install.exe_dir.join("README.md").exists(), "stray files must not land next to the exe");
    assert_eq!(report.skipped.len(), 2);
}

#[test]
fn plugins_rooted_layout_goes_under_bepinex() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let zip = sb.zip("speed.zip", &[("plugins/BattleSpeed.dll", "dll"), ("config/speed.cfg", "x = 1")]);
    install(&sb, &mut state, &zip);
    assert!(sb.has("BepInEx/plugins/BattleSpeed.dll"));
    assert!(sb.has("BepInEx/config/speed.cfg"));
}

#[test]
fn unsafe_and_unsupported_archives_are_refused() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let evil = sb.zip("evil.zip", &[("../../evil.dll", "boom")]);
    let err = installer::install_archive(&sb.install, &mut state, &evil, InstallOptions::default()).unwrap_err();
    assert!(err.contains("unsafe path"), "{err}");
    assert!(!sb.base.join("evil.dll").exists());

    let rar = sb.base.join("mod.rar");
    fs::write(&rar, b"Rar!").unwrap();
    let err = installer::install_archive(&sb.install, &mut state, &rar, InstallOptions::default()).unwrap_err();
    assert!(err.contains("only .zip"), "{err}");
    assert!(state.mods.is_empty());
}

#[test]
fn disable_moves_files_away_and_enable_brings_them_back() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let zip = sb.zip("pause.zip", &[("BepInEx/plugins/Pause/Pause.dll", "dll"), ("BepInEx/plugins/Pause/data/a.json", "{}")]);
    let id = install(&sb, &mut state, &zip).id;

    mods::set_enabled(&sb.install, &mut state, &id, false).unwrap();
    assert!(!sb.has("BepInEx/plugins/Pause/Pause.dll"));
    assert!(!sb.install.plugins().join("Pause").exists(), "the emptied mod folder is removed");
    assert!(sb.install.plugins().is_dir(), "the shared plugins folder stays");
    assert!(sb.install.disabled_dir().join(&id).join("BepInEx/plugins/Pause/Pause.dll").is_file());
    assert_eq!(mods::status(&sb.install, state.find(&id).unwrap()), ModStatus::Disabled);

    mods::set_enabled(&sb.install, &mut state, &id, true).unwrap();
    assert!(sb.has("BepInEx/plugins/Pause/Pause.dll"));
    assert!(sb.has("BepInEx/plugins/Pause/data/a.json"));
    assert!(!sb.install.disabled_dir().join(&id).exists());
    assert_eq!(mods::status(&sb.install, state.find(&id).unwrap()), ModStatus::Enabled);
}

#[test]
fn uninstall_removes_only_the_mods_own_files() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let a = install(&sb, &mut state, &sb.zip("a.zip", &[("BepInEx/plugins/A/A.dll", "a")])).id;
    let b = install(&sb, &mut state, &sb.zip("b.zip", &[("BepInEx/plugins/B/B.dll", "b")])).id;
    fs::write(sb.install.abs("BepInEx/plugins/A/saved-by-the-mod.json"), "{}").unwrap();

    mods::uninstall(&sb.install, &mut state, &a).unwrap();
    assert!(!sb.has("BepInEx/plugins/A/A.dll"));
    assert!(sb.has("BepInEx/plugins/A/saved-by-the-mod.json"), "files the manager did not install are kept");
    assert!(sb.has("BepInEx/plugins/B/B.dll"));
    assert!(state.find(&a).is_none() && state.find(&b).is_some());
}

#[test]
fn uninstall_takes_the_folders_a_mod_declares_as_generated() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let manifest = r#"{"id": "a", "generated": ["imported", "../B", "", "C:\\x", "saves/old", 7]}"#;
    let a = sb.zip("a.zip", &[("BepInEx/plugins/A/A.dll", "a"), ("BepInEx/plugins/A/manifest.json", manifest)]);
    let id = install(&sb, &mut state, &a).id;
    let b = install(&sb, &mut state, &sb.zip("b.zip", &[("BepInEx/plugins/B/B.dll", "b"), ("BepInEx/plugins/B/manifest.json", "not json")])).id;
    let made = |rel: &str| {
        let p = sb.install.abs(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "made by the mod").unwrap();
    };
    made("BepInEx/plugins/A/imported/models/tank.bin");
    made("BepInEx/plugins/A/saves/old/one.json");
    made("BepInEx/plugins/B/imported/not-declared.bin");

    // An update keeps them: converting models again takes time.
    install(&sb, &mut state, &a);
    assert!(sb.has("BepInEx/plugins/A/imported/models/tank.bin"));

    // A mod that is switched off has its files elsewhere, its generated folder stays where it was.
    mods::set_enabled(&sb.install, &mut state, &id, false).unwrap();
    mods::uninstall(&sb.install, &mut state, &id).unwrap();
    assert!(!sb.install.abs("BepInEx/plugins/A/imported").exists());
    assert!(sb.has("BepInEx/plugins/A/saves/old/one.json"), "only plain names in the mod's own folder count");
    assert!(sb.has("BepInEx/plugins/B/B.dll") && sb.has("BepInEx/plugins/B/imported/not-declared.bin"));

    mods::uninstall(&sb.install, &mut state, &b).unwrap();
    assert!(sb.has("BepInEx/plugins/B/imported/not-declared.bin"), "a broken manifest declares nothing");
}

#[test]
fn update_replaces_files_and_keeps_the_mod_disabled() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let v1 = sb.zip("Zoom Out-12-1-0-1764600000.zip", &[("ZoomOut.dll", "v1"), ("old.txt", "old")]);
    let id = install(&sb, &mut state, &v1).id;
    mods::set_enabled(&sb.install, &mut state, &id, false).unwrap();

    let v2 = sb.zip("Zoom Out-12-1-1-1764700000.zip", &[("ZoomOut.dll", "v2")]);
    let report = install(&sb, &mut state, &v2);
    assert!(report.updated);
    assert_eq!(state.mods.len(), 1);
    let m = state.find(&id).unwrap();
    assert_eq!(m.version, "1.1");
    assert!(!m.enabled, "an update must not switch a disabled mod back on");
    assert!(!sb.has("BepInEx/plugins/Zoom Out/ZoomOut.dll"));
    let stored = sb.install.disabled_dir().join(&id).join("BepInEx/plugins/Zoom Out");
    assert_eq!(fs::read_to_string(stored.join("ZoomOut.dll")).unwrap(), "v2");
    assert!(!stored.join("old.txt").exists(), "files dropped by the new version are gone");
}

#[test]
fn two_mods_cannot_claim_the_same_file() {
    let sb = Sandbox::new();
    let mut state = State::default();
    install(&sb, &mut state, &sb.zip("first.zip", &[("BepInEx/plugins/Shared/Shared.dll", "one")]));
    let second = sb.zip("second.zip", &[("BepInEx/plugins/Shared/Shared.dll", "two")]);
    let err = installer::install_archive(&sb.install, &mut state, &second, InstallOptions::default()).unwrap_err();
    assert!(err.contains("would overwrite"), "{err}");
    assert_eq!(sb.read("BepInEx/plugins/Shared/Shared.dll"), "one");
    assert_eq!(state.mods.len(), 1);
}

#[test]
fn existing_config_is_never_overwritten() {
    let sb = Sandbox::new();
    let mut state = State::default();
    fs::create_dir_all(sb.install.abs("BepInEx/config")).unwrap();
    fs::write(sb.install.abs("BepInEx/config/pause.cfg"), "key = MINE").unwrap();
    let zip = sb.zip("pause.zip", &[("BepInEx/plugins/Pause.dll", "dll"), ("BepInEx/config/pause.cfg", "key = DEFAULT")]);
    let id = install(&sb, &mut state, &zip).id;
    assert_eq!(sb.read("BepInEx/config/pause.cfg"), "key = MINE");
    mods::uninstall(&sb.install, &mut state, &id).unwrap();
    assert!(sb.has("BepInEx/config/pause.cfg"), "the player's config survives an uninstall");
}

#[test]
fn bepinex_pack_installs_as_the_loader_and_the_master_switch_works() {
    let sb = Sandbox::new();
    let mut state = State::default();
    assert_eq!(loader::state(&sb.install), LoaderState::NotInstalled);
    assert!(loader::set_active(&sb.install, false).is_err());

    let report = install(&sb, &mut state, &sb.bepinex_pack());
    assert_eq!(report.kind, ModKind::Loader);
    assert_eq!(report.id, "bepinex");
    assert!(sb.has("winhttp.dll") && sb.has("dotnet/coreclr.dll") && sb.has("BepInEx/core/LibCpp2IL.dll"));
    assert!(!sb.install.exe_dir.join("README.txt").exists());
    assert_eq!(loader::state(&sb.install), LoaderState::Active);
    assert_eq!(loader::health(&sb.install).unity_log_listening_off, Some(true));

    loader::set_active(&sb.install, false).unwrap();
    assert_eq!(loader::state(&sb.install), LoaderState::Off);
    assert!(!sb.has("winhttp.dll") && sb.has("winhttp.dll.off"));
    assert_eq!(mods::status(&sb.install, state.loader().unwrap()), ModStatus::Enabled, "switched off is not broken");

    loader::set_active(&sb.install, true).unwrap();
    assert_eq!(loader::state(&sb.install), LoaderState::Active);
    assert!(mods::set_enabled(&sb.install, &mut state, "bepinex", false).is_err());

    loader::set_active(&sb.install, false).unwrap();
    mods::uninstall(&sb.install, &mut state, "bepinex").unwrap();
    assert_eq!(loader::state(&sb.install), LoaderState::NotInstalled);
    assert!(!sb.has("winhttp.dll.off") && !sb.has("dotnet/coreclr.dll"));
}

#[test]
fn config_fix_turns_unity_log_listening_off() {
    let sb = Sandbox::new();
    assert_eq!(loader::health(&sb.install).unity_log_listening_off, None);
    assert!(loader::ensure_unity_log_listening_off(&sb.install).unwrap());
    assert_eq!(loader::health(&sb.install).unity_log_listening_off, Some(true));

    let cfg = "[Logging]\r\n\r\n## comment\r\nUnityLogListening = true\r\n\r\n[Logging.Console]\r\n\r\nEnabled = true\r\n";
    fs::write(sb.install.abs("BepInEx/config/BepInEx.cfg"), cfg).unwrap();
    assert_eq!(loader::health(&sb.install).unity_log_listening_off, Some(false));
    assert!(loader::ensure_unity_log_listening_off(&sb.install).unwrap());
    let fixed = sb.read("BepInEx/config/BepInEx.cfg");
    assert!(fixed.contains("UnityLogListening = false") && fixed.contains("Enabled = true"), "{fixed}");
    assert!(!loader::ensure_unity_log_listening_off(&sb.install).unwrap(), "already fixed");
}

#[test]
fn health_reads_the_last_launch_from_the_log() {
    let sb = Sandbox::new();
    fs::create_dir_all(sb.install.abs("BepInEx/interop")).unwrap();
    fs::write(sb.install.abs("BepInEx/LogOutput.log"), "[Message] Chainloader startup complete\n").unwrap();
    let h = loader::health(&sb.install);
    assert!(h.has_log && h.chainloader_ok && !h.metadata_error && !h.interop_ready);
    fs::write(sb.install.abs("BepInEx/interop/Assembly-CSharp.dll"), "x").unwrap();
    fs::write(sb.install.abs("BepInEx/LogOutput.log"), "[Error] Failed to find code registration or metadata registration!\n").unwrap();
    let h = loader::health(&sb.install);
    assert!(h.metadata_error && !h.chainloader_ok && h.interop_ready);
}

#[test]
fn hand_installed_mods_and_loader_are_adopted_once() {
    let sb = Sandbox::new();
    let mut state = State::default();
    install(&sb, &mut state, &sb.zip("tracked.zip", &[("BepInEx/plugins/Tracked/Tracked.dll", "t")]));
    fs::create_dir_all(sb.install.abs("BepInEx/plugins/Manual/sub")).unwrap();
    fs::write(sb.install.abs("BepInEx/plugins/Manual/Manual.dll"), "m").unwrap();
    fs::write(sb.install.abs("BepInEx/plugins/Manual/sub/data.bin"), "d").unwrap();
    fs::write(sb.install.abs("BepInEx/plugins/Single.dll"), "s").unwrap();
    fs::write(sb.install.abs("BepInEx/plugins/Tracked/written-at-runtime.json"), "{}").unwrap();
    fs::create_dir_all(sb.install.abs("BepInEx/core")).unwrap();
    fs::write(sb.install.abs("BepInEx/core/BepInEx.Core.dll"), "c").unwrap();
    fs::write(sb.install.abs("winhttp.dll"), "p").unwrap();

    assert_eq!(mods::adopt_unmanaged(&sb.install, &mut state), 3);
    assert_eq!(mods::adopt_unmanaged(&sb.install, &mut state), 0, "a second scan finds nothing new");
    let manual = state.find("manual").unwrap();
    assert_eq!(manual.source, ModSource::Manual);
    assert_eq!(manual.files.len(), 2);
    assert_eq!(state.find("single").unwrap().files, vec!["BepInEx/plugins/Single.dll".to_string()]);
    assert_eq!(state.loader().unwrap().kind, ModKind::Loader);

    mods::set_enabled(&sb.install, &mut state, "manual", false).unwrap();
    assert!(!sb.install.abs("BepInEx/plugins/Manual").exists());
    assert_eq!(mods::adopt_unmanaged(&sb.install, &mut state), 0, "a disabled mod is not adopted again");
}

#[test]
fn a_mod_with_deleted_files_is_reported_broken() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let id = install(&sb, &mut state, &sb.zip("a.zip", &[("BepInEx/plugins/A/A.dll", "a"), ("BepInEx/plugins/A/B.dll", "b")])).id;
    fs::remove_file(sb.install.abs("BepInEx/plugins/A/B.dll")).unwrap();
    assert_eq!(mods::status(&sb.install, state.find(&id).unwrap()), ModStatus::Broken { missing: 1 });
}

#[test]
fn profiles_switch_exactly_their_set_of_mods() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let a = install(&sb, &mut state, &sb.zip("a.zip", &[("BepInEx/plugins/A/A.dll", "a")])).id;
    let b = install(&sb, &mut state, &sb.zip("b.zip", &[("BepInEx/plugins/B/B.dll", "b")])).id;
    let c = install(&sb, &mut state, &sb.zip("c.zip", &[("BepInEx/plugins/C/C.dll", "c")])).id;

    mods::set_enabled(&sb.install, &mut state, &b, false).unwrap();
    mods::snapshot_profile(&mut state, "Campaign");
    mods::set_enabled(&sb.install, &mut state, &a, false).unwrap();
    mods::set_enabled(&sb.install, &mut state, &b, true).unwrap();
    mods::snapshot_profile(&mut state, "Skirmish");

    assert_eq!(mods::apply_profile(&sb.install, &mut state, "Campaign").unwrap(), 2);
    assert!(sb.has("BepInEx/plugins/A/A.dll") && !sb.has("BepInEx/plugins/B/B.dll") && sb.has("BepInEx/plugins/C/C.dll"));
    assert_eq!(mods::apply_profile(&sb.install, &mut state, "Campaign").unwrap(), 0);
    mods::uninstall(&sb.install, &mut state, &c).unwrap();
    assert!(state.profiles.iter().all(|p| !p.enabled.contains(&c)));
    assert!(mods::apply_profile(&sb.install, &mut state, "Nope").is_err());
}

#[test]
fn state_survives_a_save_and_a_corrupt_file_is_set_aside() {
    let sb = Sandbox::new();
    let mut state = State::default();
    install(&sb, &mut state, &sb.zip("a.zip", &[("BepInEx/plugins/A/A.dll", "a")]));
    state.lang = Some("ru".into());
    state.save(&sb.install).unwrap();
    let loaded = State::load(&sb.install);
    assert_eq!(loaded.mods, state.mods);
    assert_eq!(loaded.lang.as_deref(), Some("ru"));

    fs::write(sb.install.state_file(), "{ not json").unwrap();
    assert!(State::load(&sb.install).mods.is_empty());
    assert!(sb.install.manager_dir().join("state.json.bad").is_file());
}

#[test]
fn purge_returns_the_game_folder_to_stock() {
    let sb = Sandbox::new();
    let mut state = State::default();
    install(&sb, &mut state, &sb.bepinex_pack());
    let id = install(&sb, &mut state, &sb.zip("a.zip", &[("BepInEx/plugins/A/A.dll", "a")])).id;
    mods::set_enabled(&sb.install, &mut state, &id, false).unwrap();
    state.nexus_api_key = Some("secret".into());
    state.save(&sb.install).unwrap();

    loader::purge_all(&sb.install, &mut state).unwrap();
    let mut left: Vec<String> = fs::read_dir(&sb.install.exe_dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, vec!["DawnOfWar4.exe".to_string(), "GameAssembly.dll".to_string()]);
    assert!(state.mods.is_empty() && state.nexus_api_key.is_none());
}

#[test]
fn catalog_downloads_are_checked_against_their_checksum() {
    let sb = Sandbox::new();
    let zip = sb.zip("cat.zip", &[("BepInEx/plugins/Cat/Cat.dll", "meow")]);
    let dest = sb.install.downloads_dir();
    let src = zip.to_string_lossy().into_owned();

    let err = dow4mm::net::download(&src, &dest, Some("00ff"), |_, _| {}).unwrap_err();
    assert!(err.contains("checksum"), "{err}");
    assert!(fs::read_dir(&dest).unwrap().next().is_none(), "a rejected download leaves nothing behind");

    let mut seen = 0;
    let got = dow4mm::net::download(&src, &dest, None, |done, _| seen = done).unwrap();
    assert_eq!(seen, fs::metadata(&zip).unwrap().len());
    let mut state = State::default();
    let opts = InstallOptions { name: Some("Cat Mod".into()), version: Some("2.0".into()), nexus_id: None, source: ModSource::Catalog { catalog_id: "cat".into() } };
    let report = installer::install_archive(&sb.install, &mut state, &got, opts).unwrap();
    assert_eq!((report.id.as_str(), report.version.as_str()), ("cat-mod", "2.0"));

    let catalog = dow4mm::net::parse_catalog(r#"{"name":"Test","mods":[{"id":"cat","name":"Cat Mod","version":"2.0","download_url":"https://example.invalid/cat.zip"}]}"#).unwrap();
    assert_eq!(catalog.mods[0].id, "cat");
    assert!(dow4mm::net::same_version("v2.0", "2.0 "));
    assert_eq!(dow4mm::net::file_name_from_url("https://cdn.example/Zoom%20Out-12-1-0-1764600000.zip?md5=abc&expires=1"), "Zoom Out-12-1-0-1764600000.zip");
}

#[test]
fn nexus_picks_the_newest_main_file() {
    use dow4mm::net::{pick_latest_file, NexusFile};
    let f = |id, cat: &str, ts| NexusFile { file_id: id, category_name: Some(cat.into()), uploaded_timestamp: ts, ..Default::default() };
    let picked = pick_latest_file(vec![f(1, "MAIN", 10), f(2, "OLD_VERSION", 5), f(3, "MAIN", 20), f(4, "OPTIONAL", 30)]).unwrap();
    assert_eq!(picked.file_id, 3);
    assert_eq!(pick_latest_file(vec![f(7, "OPTIONAL", 1), f(8, "OPTIONAL", 2)]).unwrap().file_id, 8);
    assert!(pick_latest_file(vec![]).is_none());
}

#[test]
fn steam_library_paths_are_read_from_vdf() {
    let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t\t\"label\"\t\t\"\"\n\t}\n}\n";
    let paths = dow4mm::paths::parse_library_paths(vdf);
    assert_eq!(paths, vec![PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("D:\\SteamLibrary")]);
}

/// Needs internet, so it only runs on request: `./build.sh test -- --ignored`.
#[test]
#[ignore]
fn live_https_download_works() {
    let sb = Sandbox::new();
    let text = dow4mm::net::fetch_text("https://static.rust-lang.org/dist/channel-rust-stable.toml.sha256").unwrap();
    assert!(text.len() >= 64, "{text}");
    let got = dow4mm::net::download("https://static.rust-lang.org/dist/channel-rust-stable.toml.sha256", &sb.install.downloads_dir(), None, |_, _| {}).unwrap();
    assert_eq!(got.file_name().unwrap().to_string_lossy(), "channel-rust-stable.toml.sha256");
    assert!(fs::metadata(&got).unwrap().len() >= 64);
    let err = dow4mm::net::nexus_validate("not-a-real-key").unwrap_err();
    assert!(err.contains("rejected the API key"), "{err}");
}

impl Sandbox {
    /// Pack `files` into a `.7z` with the same library the manager reads them with.
    fn sevenz(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let stage = self.base.join(format!("stage-{}", COUNTER.fetch_add(1, Ordering::SeqCst)));
        for (entry, body) in files {
            let p = stage.join(entry);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }
        let path = self.base.join(name);
        sevenz_rust2::compress_to_path(&stage, &path).expect("7z should be written");
        path
    }
}

#[test]
fn sevenz_archives_install_like_zips() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let archive = sb.sevenz(
        "Worldscar-31-2-1-1764600000.7z",
        &[
            ("BepInEx/plugins/Worldscar/Worldscar.dll", "dll"),
            ("BepInEx/plugins/Worldscar/data/presets.json", "{\"a\":1}"),
            ("BepInEx/plugins/Worldscar/empty.flag", ""),
            ("BepInEx/config/worldscar.cfg", "corpses = 50"),
            ("README.txt", "docs"),
        ],
    );
    let report = install(&sb, &mut state, &archive);
    assert_eq!((report.id.as_str(), report.version.as_str(), report.kind), ("nexus-31", "2.1", ModKind::Plugin));
    assert_eq!(sb.read("BepInEx/plugins/Worldscar/Worldscar.dll"), "dll");
    assert_eq!(sb.read("BepInEx/plugins/Worldscar/data/presets.json"), "{\"a\":1}");
    assert_eq!(sb.read("BepInEx/plugins/Worldscar/empty.flag"), "", "files without data are still created");
    assert_eq!(sb.read("BepInEx/config/worldscar.cfg"), "corpses = 50");
    assert!(!sb.install.exe_dir.join("README.txt").exists());
    assert_eq!(report.written, 4);

    mods::set_enabled(&sb.install, &mut state, "nexus-31", false).unwrap();
    assert!(!sb.has("BepInEx/plugins/Worldscar/Worldscar.dll"));
    mods::uninstall(&sb.install, &mut state, "nexus-31").unwrap();
    assert!(!sb.install.plugins().join("Worldscar").exists());
}

#[test]
fn sevenz_update_replaces_a_zip_install_and_loose_files_get_a_folder() {
    let sb = Sandbox::new();
    let mut state = State::default();
    install(&sb, &mut state, &sb.zip("Zoom Out-12-1-0-1764600000.zip", &[("ZoomOut.dll", "v1")]));
    let report = install(&sb, &mut state, &sb.sevenz("Zoom Out-12-1-5-1764700000.7z", &[("ZoomOut.dll", "v2"), ("extra/notes.txt", "n")]));
    assert!(report.updated);
    assert_eq!(state.mods.len(), 1);
    assert_eq!(state.find("nexus-12").unwrap().version, "1.5");
    assert_eq!(sb.read("BepInEx/plugins/Zoom Out/ZoomOut.dll"), "v2");
    assert_eq!(sb.read("BepInEx/plugins/Zoom Out/extra/notes.txt"), "n");
}

#[test]
fn a_broken_sevenz_is_refused_without_touching_the_game() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let bad = sb.base.join("broken.7z");
    fs::write(&bad, b"7z\xBC\xAF\x27\x1C this is not really an archive").unwrap();
    let err = installer::install_archive(&sb.install, &mut state, &bad, InstallOptions::default()).unwrap_err();
    assert!(err.contains("cannot be opened as 7z"), "{err}");
    assert!(state.mods.is_empty() && !sb.install.bepinex().exists());
}

/// Checks an archive made by the real 7-Zip program: `DOW4MM_TEST_7Z=<file.7z> ./build.sh test -- --ignored real_7zip`.
/// The archive must hold `BepInEx/plugins/Real/Real.dll` and `BepInEx/plugins/Real/big.bin`.
#[test]
#[ignore]
fn real_7zip_archive_installs() {
    let Ok(path) = std::env::var("DOW4MM_TEST_7Z") else { return };
    let sb = Sandbox::new();
    let mut state = State::default();
    let report = install(&sb, &mut state, Path::new(&path));
    assert_eq!(report.written, 2);
    assert_eq!(sb.read("BepInEx/plugins/Real/Real.dll"), "MZ real dll body");
    let big = fs::read(sb.install.abs("BepInEx/plugins/Real/big.bin")).unwrap();
    assert_eq!(big.len(), 3_000_000);
    assert!(big.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
}

#[test]
fn command_line_parses_and_runs_against_a_game_folder() {
    use dow4mm::cli::{self, Command};
    let args = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(cli::parse(&args(&["--lang", "ru"])).unwrap(), vec![]);
    assert_eq!(
        cli::parse(&args(&["--game", "X", "--install", "a.zip", "--loader", "off", "--list"])).unwrap(),
        vec![Command::Install("a.zip".into()), Command::Loader(false), Command::List]
    );
    assert!(cli::parse(&args(&["--loader", "maybe"])).is_err());
    assert!(cli::parse(&args(&["--install"])).is_err());

    let sb = Sandbox::new();
    let root = Some(sb.install.root.clone());
    assert_eq!(cli::run(root.clone(), &[Command::Install(sb.bepinex_pack())]), 0);
    assert_eq!(loader::state(&sb.install), LoaderState::Active);
    let zip = sb.zip("Zoom Out-12-1-0-1764600000.zip", &[("ZoomOut.dll", "z")]);
    assert_eq!(cli::run(root.clone(), &[Command::Install(zip), Command::Disable("nexus-12".into()), Command::Loader(false), Command::List]), 0);
    let state = State::load(&sb.install);
    assert!(!state.find("nexus-12").unwrap().enabled);
    assert_eq!(loader::state(&sb.install), LoaderState::Off);
    assert_eq!(cli::run(root.clone(), &[Command::Uninstall("no-such-mod".into())]), 1);
    assert_eq!(cli::run(Some(sb.base.join("nowhere")), &[Command::List]), 1);
}

#[test]
fn loader_version_comes_from_the_archive_name() {
    assert_eq!(installer::loader_version_from_name("BepInEx-DoW4-be.793-r1.zip").as_deref(), Some("be.793-r1"));
    assert_eq!(installer::loader_version_from_name("BepInEx-Unity.IL2CPP-win-x64-6.0.0-be.793+dbc82f0.zip").as_deref(), Some("be.793"));
    assert_eq!(installer::loader_version_from_name("Zoom Out-12-1-0.zip"), None);
    let sb = Sandbox::new();
    let mut state = State::default();
    let pack = sb.bepinex_pack();
    let renamed = sb.base.join("BepInEx-DoW4-be.793-r1.zip");
    fs::copy(&pack, &renamed).unwrap();
    assert_eq!(install(&sb, &mut state, &renamed).version, "be.793-r1");
}

#[test]
fn the_official_catalog_file_is_valid() {
    let text = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/catalog/catalog.json")).unwrap();
    let catalog = dow4mm::net::parse_catalog(&text).unwrap();
    let loader = catalog.mods.iter().find(|m| m.id == dow4mm::net::LOADER_CATALOG_ID).expect("loader entry");
    assert!(loader.download_url.starts_with("https://github.com/NVG-Games/dow4-mod-manager/releases/download/loader-"));
    for m in &catalog.mods {
        let sha = m.sha256.as_deref().unwrap_or_default();
        assert!(sha.len() == 64 && sha.chars().all(|c| c.is_ascii_hexdigit()), "{}: every download is checked", m.id);
        assert!(m.download_url.starts_with("https://github.com/NVG-Games/") && m.download_url.ends_with(".zip"), "{}", m.id);
        assert!(!m.description.is_empty() && !m.description_ru.is_empty(), "{}: described in both languages", m.id);
    }
    assert!(dow4mm::net::DEFAULT_CATALOG_URL.ends_with("/catalog/catalog.json"));
}

/// The way of a mod from the catalog into the game, with a catalog and an archive on the disk instead of the net.
#[test]
fn command_line_gets_a_mod_from_the_catalog() {
    let sb = Sandbox::new();
    let zip = sb.zip("Guard-0.1.0.zip", &[("BepInEx/plugins/Guard/Guard.dll", "guard")]);
    let sha: String = {
        use sha2::{Digest, Sha256};
        Sha256::digest(fs::read(&zip).unwrap()).iter().map(|b| format!("{b:02x}")).collect()
    };
    let catalog = sb.base.join("catalog.json");
    let write = |sha: &str| {
        let text = serde_json::json!({"name": "test", "mods": [{"id": "guard", "name": "The Guard", "version": "0.1.0", "download_url": zip.to_string_lossy(), "sha256": sha}]});
        fs::write(&catalog, text.to_string()).unwrap();
    };
    let state = State { catalog_url: Some(catalog.to_string_lossy().into_owned()), ..State::default() };
    state.save(&sb.install).unwrap();
    let run = |id: &str| dow4mm::cli::run(Some(sb.install.root.clone()), &[dow4mm::cli::Command::Get(id.into())]);

    write(&"0".repeat(64));
    assert_eq!(run("guard"), 1, "a download that does not match its checksum is refused");
    assert!(!sb.has("BepInEx/plugins/Guard/Guard.dll"));
    write(&sha);
    assert_eq!(run("nobody"), 1);
    assert_eq!(run("guard"), 0);
    assert_eq!(sb.read("BepInEx/plugins/Guard/Guard.dll"), "guard");
    let state = State::load(&sb.install);
    let m = state.plugins().next().unwrap();
    assert_eq!((m.name.as_str(), m.version.as_str()), ("The Guard", "0.1.0"));
    assert_eq!(m.source, ModSource::Catalog { catalog_id: "guard".into() });
    assert!(zip.exists(), "the source archive stays");
}

#[test]
fn command_line_rejects_missing_values_and_unknown_arguments() {
    use dow4mm::cli;
    let args = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    for bad in [
        &["--uninstall", "example", "--game"][..],
        &["--game", "--list"][..],
        &["--list", "--uninstal", "example"][..],
        &["--lsit"][..],
        &["--list", "stray"][..],
        &["--install", "--list"][..],
    ] {
        assert!(cli::parse(&args(bad)).is_err(), "{bad:?} must be rejected");
    }
    assert!(cli::parse(&args(&["--game", "D:/Games/DoW4", "--lang", "en", "--tab", "mods"])).unwrap().is_empty());
}

#[test]
fn plugin_archives_never_get_a_loader_version_guess() {
    let sb = Sandbox::new();
    let mut state = State::default();
    let zip = sb.zip("Tribe.2 Mod.zip", &[("BepInEx/plugins/Tribe/Tribe.dll", "t")]);
    let report = install(&sb, &mut state, &zip);
    assert_eq!(report.kind, ModKind::Plugin);
    assert_eq!(report.version, "?");
}
