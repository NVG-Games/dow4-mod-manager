<p align="center"><img src="assets/icon.png" width="96" alt=""></p>

<h1 align="center">DoW4 Mod Manager</h1>

<p align="center">
  A portable, one-file mod manager for <b>Warhammer 40,000: Dawn of War IV</b>.<br>
  Install mods by dropping an archive, switch them on and off, and get a clean game back in one click before multiplayer.
</p>

<p align="center">
  <a href="https://github.com/NVG-Games/dow4-mod-manager/releases/latest/download/DoW4ModManager.exe"><b>⬇ Download DoW4ModManager.exe</b></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/NVG-Games/dow4-mod-manager/releases">All releases</a>
  &nbsp;·&nbsp;
  <a href="README.ru.md">Русская версия</a>
</p>

<p align="center">
  <a href="https://github.com/NVG-Games/dow4-mod-manager/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/NVG-Games/dow4-mod-manager/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/NVG-Games/dow4-mod-manager/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/NVG-Games/dow4-mod-manager"></a>
  <a href="https://github.com/NVG-Games/dow4-mod-manager/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/NVG-Games/dow4-mod-manager/total"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/github/license/NVG-Games/dow4-mod-manager"></a>
</p>

![The Mods tab](docs/mods.png)

## Why

Dawn of War IV mods run through BepInEx and are installed by copying files into the game folder by hand. That is easy to get wrong, and a modded game falls out of sync in multiplayer. This tool does the copying for you and gives you one switch that turns every mod off without deleting anything.

- **One file.** About 4 MB, no installer, nothing else to download.
- **Leaves no traces.** Nothing is written to the registry or to your user profile.
- **Safe to undo.** Every mod can be switched off, removed, or wiped along with BepInEx in one click.

## Features

| | |
|---|---|
| **Drop to install** | Drop a `.zip` or `.7z` onto the window. The manager works out the archive layout itself and installs the BepInEx pack the same way. |
| **Per-mod switches** | Turn a mod off without uninstalling it. Its files are moved out of the game's reach and come back when you switch it on. |
| **Clean game in one click** | "Switch all mods off" disables the mod loader as a whole. The game starts unmodified; one more click brings your mods back. |
| **Profiles** | Remember sets of enabled mods, for example one for the campaign and one for skirmish, and switch between them. |
| **Updates** | Installing a newer archive replaces the old version, keeps the mod's on/off state, and never overwrites your settings in `BepInEx/config`. |
| **Finds what you already have** | Mods and a BepInEx you installed by hand are picked up and become manageable. |
| **BepInEx health check** | Shows whether the loader is installed, whether the config setting Dawn of War IV needs is in place (with a Fix button), and how the last launch went. |
| **Mod catalog** | The NVG Games catalog is built in; you can point the manager at any other JSON list of mods with direct links and install them in one click. |
| **Nexus Mods** | With your personal API key: browse trending and new mods and check your mods for updates. |
| **English and Russian** | The interface follows your Windows language and can be switched at any time. |

<p align="center">
  <img alt="Clean game mode" src="docs/clean-game.png" width="49%">
  <img alt="BepInEx health check" src="docs/bepinex.png" width="49%">
</p>

## Getting started

1. Download [`DoW4ModManager.exe`](https://github.com/NVG-Games/dow4-mod-manager/releases/latest/download/DoW4ModManager.exe) and put it anywhere you like.
2. Run it. The game is found through Steam automatically; if it is not, paste the game folder into the field.
3. Install the mod loader: open the **BepInEx** tab and press **Install BepInEx**. The manager downloads [our BepInEx build for Dawn of War IV](loader) from the NVG Games catalog.
4. Open the **Get mods** tab and press **Install** next to a mod, for example [Astra Militarum](https://github.com/NVG-Games/dow4-astra-militarum), or drop any mod's archive onto the window. Then press **Play**.

The first game launch after installing BepInEx takes a few minutes and needs internet access: BepInEx prepares its files for your game version. This happens again after each game update.

Windows SmartScreen may warn about the file because it is not code-signed. Choose **More info → Run anyway**. Each release ships a `.sha256` file if you want to verify the download.

## Before multiplayer

Gameplay mods change the simulation, and Dawn of War IV multiplayer expects every player to run the same one. Press **Switch all mods off** before you go online. The status bar turns green and says **CLEAN GAME**; your mods, their settings and their on/off switches stay exactly as they were.

## What it writes, and how to remove it

The manager keeps everything in two places:

- `<game>/DawnOfWar4/_dow4mm/` holds the list of installed mods, the files of switched-off mods, your profiles, and your Nexus API key if you entered one.
- `dow4mm.json` next to the exe exists only if you set the game path by hand.

To remove the manager, delete the exe. To also remove every mod, BepInEx and the `_dow4mm` folder, use **Settings → Return the game to stock** first.

Your Nexus API key is stored as plain text in `_dow4mm/state.json`, because a portable program has no protected storage. Do not share that file.

## Good to know

- **Windows 10 or 11, 64-bit.** The Steam version of the game is supported.
- **`.rar` and password-protected `.7z` are not supported.** Unpack them and drop a `.zip` instead.
- **Nexus Mods only allows one-click downloads for Premium accounts.** With a free account the manager opens the mod's page in your browser, and you drop the downloaded file onto the window.
- **There is no file picker.** Drop the archive or paste its path. Windows remembers folders opened through its file dialog in the registry, which would break the "no traces" rule.
- **The NVG Games catalog is small for now:** it holds our BepInEx build and [Astra Militarum](https://github.com/NVG-Games/dow4-astra-militarum), which adds the Imperial Guard as a playable faction. The format is described below; anyone can host their own.
- **This is an early release.** Installing, switching, updating and removing mods is covered by automated tests on a copy of the game's folder layout. Please [open an issue](https://github.com/NVG-Games/dow4-mod-manager/issues) if something goes wrong, and attach the log from the **Log** tab.

## Mod catalog format

A catalog is a JSON file reachable by URL or file path. See [`catalog.example.json`](catalog.example.json).

```json
{
  "name": "My DoW4 catalog",
  "mods": [
    {
      "id": "zoom-out",
      "name": "Zoom Out",
      "version": "1.0",
      "download_url": "https://example.com/files/ZoomOut-1.0.zip",
      "author": "someone",
      "description": "Lets the camera zoom out further.",
      "homepage": "https://example.com/zoom-out",
      "sha256": null
    }
  ]
}
```

`id`, `name`, `version` and `download_url` are required. `download_url` must point straight at a `.zip` or `.7z`. When `sha256` is set, a download that does not match is discarded. `description_ru` is shown instead of `description` when the window is in Russian.

Removing a mod deletes the files that came with it and leaves alone what it wrote later, such as saved settings. A mod that fills a folder by itself and can fill it again names it in the `manifest.json` in its own plugin folder, and the folder goes with the mod: `"generated": ["imported"]`.

## Building from source

You need [Rust](https://rustup.rs) on Windows.

```
cargo test
cargo build --release
```

The exe is written to `target/release/dow4mm.exe`. Useful flags: `--game <folder>` to point at a game folder and `--lang en|ru`.

### Command line

The same operations work without the window, for scripts and support. Run them from a terminal:

```
DoW4ModManager.exe --list
DoW4ModManager.exe --install "BepInEx-DoW4-be.793-r1.zip" --install "SomeMod.zip"
DoW4ModManager.exe --get bepinex-dow4 --get astra-militarum          (from the catalog)
DoW4ModManager.exe --disable <mod id>    --enable <mod id>    --uninstall <mod id>
DoW4ModManager.exe --loader off          (clean game)    --loader on
```

Every command accepts `--game <folder>`. A folder given that way is used or rejected, never replaced by the auto-detected one. The exit code is 0 on success and 1 on any error.

### The BepInEx build for Dawn of War IV

[`loader/`](loader) builds the loader package the catalog offers: the official BepInEx 6 build 793 zip (checked by SHA-256), `LibCpp2IL.dll` rebuilt from the matching Cpp2IL commit with [a one-line limit change](loader/LibCpp2IL-generic-method-limit.patch), and `UnityLogListening = false`. Every other method of the rebuilt DLL is identical to the stock one. The [Loader workflow](.github/workflows/loader.yml) builds it on pull requests and publishes it from a `loader-*` tag as a release that is not marked latest.

| File | What it does |
|---|---|
| `src/paths.rs` | finds the game, names the places inside it |
| `src/state.rs` | the manager's state in `_dow4mm/state.json` |
| `src/installer.rs` | reads `.zip` and `.7z` archives and installs them |
| `src/mods.rs` | switching, removing, profiles, adopting hand-installed mods |
| `src/loader.rs` | BepInEx: state, the master switch, config, log, full cleanup |
| `src/net.rs` | catalog, downloads, Nexus Mods API |
| `src/ui.rs` | the window, built with [egui](https://github.com/emilk/egui) |
| `tests/core.rs` | tests of everything above except the window |

Releases are built by GitHub Actions from a version tag; see [`.github/workflows`](.github/workflows).

## Credits

- [BepInEx](https://github.com/BepInEx/BepInEx), the mod loader.
- [BepInEx Pack for Dawn of War 4](https://www.nexusmods.com/warhammer40000dawnofwariv/mods/2) by ToasterOven0714, who found the two fixes this game needs; our loader build applies the same fixes to the official BepInEx zip.
- [Cpp2IL](https://github.com/SamboyCoding/Cpp2IL) by Samboy063.

## License and disclaimer

[MIT](LICENSE) © NVG Games.

This is an unofficial fan-made tool. It is not affiliated with or endorsed by Games Workshop, KING Art Games or Deep Silver. Warhammer 40,000 and Dawn of War are trademarks of their respective owners. The manager contains no game files and no mods.
