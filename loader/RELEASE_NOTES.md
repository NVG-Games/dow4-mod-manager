BepInEx 6 for Dawn of War IV: the official BepInEx bleeding-edge build 793 (IL2CPP, Windows x64) with two changes the game needs.

- `BepInEx/core/LibCpp2IL.dll` is rebuilt from Cpp2IL commit 558ddd9, the version build 793 ships, with one line changed (`LibCpp2IL-generic-method-limit.patch`): Dawn of War IV has 870,094 generic method specs, above the stock sanity limit of 0xC0000. Every other method of the DLL is identical to the stock one.
- `BepInEx/config/BepInEx.cfg` sets `UnityLogListening = false`; with it on, the game crashes at startup.

**Install:** in [DoW4 Mod Manager](https://github.com/NVG-Games/dow4-mod-manager) open the BepInEx tab and press "Install", or drop this zip onto the manager's window. The first game launch afterwards takes a few minutes and needs internet.

Built by `loader/build_loader.py` in this repository from the official BepInEx zip (checked by SHA-256) and the Cpp2IL source. Licences (BepInEx LGPL-2.1, Il2CppInterop LGPL-3.0, UnityDoorstop LGPL-2.1, HarmonyX MIT, Cpp2IL MIT) are inside the zip in `BepInEx/licenses`.
