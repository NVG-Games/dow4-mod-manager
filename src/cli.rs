//! Command-line mode: the same operations as the window, for scripts, support and automated tests.
//!
//! dow4mm --list
//! dow4mm --install <archive.zip|archive.7z> [--install <another>]
//! dow4mm --get <catalog id> [--get <another>]
//! dow4mm --enable <mod id> | --disable <mod id> | --uninstall <mod id>
//! dow4mm --loader on|off
//! Every command accepts --game <folder>. Exit code 0 on success, 1 on any error.

use crate::installer::{self, InstallOptions};
use crate::loader::{self, LoaderState};
use crate::mods::{self, ModStatus};
use crate::net;
use crate::paths::{self, GameInstall};
use crate::state::{ModKind, ModSource, State};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    List,
    Install(PathBuf),
    Get(String),
    Enable(String),
    Disable(String),
    Uninstall(String),
    Loader(bool),
}

/// The commands found in the arguments. Empty means "open the window".
/// Every option must have its value, and anything unknown is an error, so a typo never runs
/// a different command or falls back to the auto-detected game.
pub fn parse(args: &[String]) -> Result<Vec<Command>, String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| match it.next() {
            Some(v) if !v.starts_with("--") => Ok(v.clone()),
            _ => Err(format!("{name} needs a value")),
        };
        match arg.as_str() {
            "--list" => out.push(Command::List),
            "--install" => out.push(Command::Install(PathBuf::from(value("--install")?))),
            "--get" => out.push(Command::Get(value("--get")?)),
            "--enable" => out.push(Command::Enable(value("--enable")?)),
            "--disable" => out.push(Command::Disable(value("--disable")?)),
            "--uninstall" => out.push(Command::Uninstall(value("--uninstall")?)),
            "--loader" => match value("--loader")?.as_str() {
                "on" => out.push(Command::Loader(true)),
                "off" => out.push(Command::Loader(false)),
                other => return Err(format!("--loader takes on or off, not {other}")),
            },
            // Options shared with the window; checked here, read by main.
            "--game" | "--lang" | "--tab" | "--screenshot" => {
                value(arg)?;
            }
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    Ok(out)
}

fn print_list(install: &GameInstall, state: &State) {
    let loader_state = match loader::state(install) {
        LoaderState::Active => "installed, mods on",
        LoaderState::Off => "installed, mods off (clean game)",
        LoaderState::NotInstalled => "not installed",
    };
    println!("game:    {}", install.root.display());
    println!("version: {}", install.game_version().unwrap_or_else(|| "?".into()));
    println!("loader:  {loader_state}");
    let health = loader::health(install);
    println!(
        "health:  config ok={:?} last launch loaded mods={} metadata error={} interop ready={}",
        health.unity_log_listening_off, health.chainloader_ok, health.metadata_error, health.interop_ready
    );
    for m in &state.mods {
        let status = match mods::status(install, m) {
            ModStatus::Enabled => "on".to_string(),
            ModStatus::Disabled => "off".to_string(),
            ModStatus::Broken { missing } => format!("broken ({missing} files missing)"),
        };
        let kind = if m.kind == ModKind::Loader { " [loader]" } else { "" };
        println!("  {:<28} {:<10} {:<8} {}{}", m.id, m.version, status, m.name, kind);
    }
}

fn print_report(report: &installer::InstallReport) {
    let verb = if report.updated { "updated" } else { "installed" };
    println!("{verb} {} {} ({}, {} files, {} skipped)", report.name, report.version, report.id, report.written, report.skipped.len());
}

/// Downloads a mod from the catalog the window uses, checks it against its SHA-256 and installs it.
fn get(install: &GameInstall, state: &mut State, id: &str) -> Result<installer::InstallReport, String> {
    let src = state.catalog_url.clone().unwrap_or_else(|| net::DEFAULT_CATALOG_URL.to_string());
    let catalog = net::fetch_catalog(&src)?;
    let cm = catalog.mods.into_iter().find(|m| m.id == id).ok_or_else(|| format!("the catalog {src} has no {id}"))?;
    let archive = net::download(&cm.download_url, &install.downloads_dir(), cm.sha256.as_deref(), |_, _| {})?;
    let opts = InstallOptions {
        name: Some(cm.name.clone()),
        version: Some(cm.version.clone()),
        nexus_id: cm.nexus_id,
        source: ModSource::Catalog { catalog_id: cm.id.clone() },
    };
    let report = installer::install_archive(install, state, &archive, opts);
    let _ = std::fs::remove_file(&archive);
    paths::prune_empty_dirs(&install.downloads_dir(), &install.manager_dir());
    report
}

fn apply(install: &GameInstall, state: &mut State, cmd: &Command) -> Result<(), String> {
    let changes_game = !matches!(cmd, Command::List);
    if changes_game && install.is_game_running() {
        return Err("close the game first: its files are in use".into());
    }
    match cmd {
        Command::List => print_list(install, state),
        Command::Install(path) => {
            print_report(&installer::install_archive(install, state, path, InstallOptions::default())?);
        }
        Command::Get(id) => print_report(&get(install, state, id)?),
        Command::Enable(id) => {
            mods::set_enabled(install, state, id, true)?;
            println!("enabled {id}");
        }
        Command::Disable(id) => {
            mods::set_enabled(install, state, id, false)?;
            println!("disabled {id}");
        }
        Command::Uninstall(id) => {
            mods::uninstall(install, state, id)?;
            println!("removed {id}");
        }
        Command::Loader(on) => {
            loader::set_active(install, *on)?;
            println!("mods are {}", if *on { "on" } else { "off: the game starts clean" });
        }
    }
    Ok(())
}

/// Runs the commands against the game and returns the process exit code.
pub fn run(game: Option<PathBuf>, commands: &[Command]) -> i32 {
    // A folder given on the command line is used or rejected, never swapped for the auto-detected one.
    let found = match game.as_deref() {
        Some(path) => GameInstall::from_any(path),
        None => paths::detect(),
    };
    let Some(install) = found else {
        match game {
            Some(path) => eprintln!("DawnOfWar4.exe was not found in {}", path.display()),
            None => eprintln!("Dawn of War IV was not found; pass --game <folder>"),
        }
        return 1;
    };
    let mut state = State::load(&install);
    if mods::adopt_unmanaged(&install, &mut state) > 0 {
        println!("picked up mods that were installed by hand");
    }
    let mut code = 0;
    for cmd in commands {
        if let Err(e) = apply(&install, &mut state, cmd) {
            eprintln!("error: {e}");
            code = 1;
            break;
        }
    }
    let changed = commands.iter().any(|c| !matches!(c, Command::List));
    if changed || install.state_file().is_file() {
        if let Err(e) = state.save(&install) {
            eprintln!("error: {e}");
            code = 1;
        }
    }
    code
}
