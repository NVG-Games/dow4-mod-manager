"""Builds the BepInEx loader package for Dawn of War IV from official sources.

What it does, step by step:
  1. Downloads the official BepInEx 6 bleeding-edge build (IL2CPP, Windows x64) and checks its SHA-256.
  2. Checks out Cpp2IL at the exact commit that build ships, applies LibCpp2IL-generic-method-limit.patch,
     and builds LibCpp2IL.dll for .NET 6 (the stock limit rejects Dawn of War IV's metadata).
  3. Writes a zip with the official files, the rebuilt LibCpp2IL.dll, a BepInEx.cfg with
     UnityLogListening = false (the game crashes at startup otherwise), licences and a README.

Usage:  python loader/build_loader.py <work dir> <out dir>
Needs:  git and a .NET SDK able to build net6.0 (9.x works; Cpp2IL's global.json asks for 9.0).
Nothing from the game is downloaded or included.
"""
import hashlib
import os
import shutil
import subprocess
import sys
import urllib.request
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))

BEPINEX_BUILD = "793"
BEPINEX_VERSION = "6.0.0-be.793+dbc82f0"
BEPINEX_URL = "https://builds.bepinex.dev/projects/bepinex_be/793/BepInEx-Unity.IL2CPP-win-x64-6.0.0-be.793%2Bdbc82f0.zip"
BEPINEX_SHA256 = "5b63d7d0e92a2448ccd13b738ff95ff1cc1026c6d718555d4df8e6c824953ac4"

CPP2IL_REPO = "https://github.com/SamboyCoding/Cpp2IL.git"
CPP2IL_COMMIT = "558ddd98642010897d54316b51fbaa7889fda093"  # = LibCpp2IL 2022.1.0-development.1452 inside be.793
PATCH = os.path.join(HERE, "LibCpp2IL-generic-method-limit.patch")

PACKAGE_REVISION = "1"  # bump when the package changes but BepInEx does not
PACKAGE_NAME = f"BepInEx-DoW4-be.{BEPINEX_BUILD}-r{PACKAGE_REVISION}"

LICENCES = {
    "BepInEx.txt": "https://raw.githubusercontent.com/BepInEx/BepInEx/master/LICENSE",
    "Il2CppInterop.txt": "https://raw.githubusercontent.com/BepInEx/Il2CppInterop/master/LICENSE",
    "UnityDoorstop.txt": "https://raw.githubusercontent.com/NeighTools/UnityDoorstop/master/LICENSE",
    "HarmonyX.txt": "https://raw.githubusercontent.com/BepInEx/HarmonyX/master/LICENSE",
}

CFG = """## Settings for Dawn of War IV, set by the DoW4 Mod Manager loader package.
## BepInEx adds every other setting with its default value on the first launch.

[Logging]

## Forwarding Unity's log into BepInEx makes Dawn of War IV crash at startup.
UnityLogListening = false
"""


def run(cmd, cwd=None):
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, cwd=cwd, check=True)


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def download(url, dest):
    req = urllib.request.Request(url, headers={"User-Agent": "dow4mm-loader-build"})
    with urllib.request.urlopen(req, timeout=120) as resp, open(dest, "wb") as out:
        shutil.copyfileobj(resp, out)


def build_libcpp2il(work):
    src = os.path.join(work, "cpp2il")
    if not os.path.isdir(os.path.join(src, ".git")):
        run(["git", "init", "-q", src])
    # Fetch unless the pinned commit is already there; an earlier run may have stopped mid-fetch.
    have = subprocess.run(["git", "-C", src, "cat-file", "-e", CPP2IL_COMMIT + "^{commit}"], capture_output=True).returncode == 0
    if not have:
        run(["git", "-C", src, "fetch", "-q", "--depth", "1", CPP2IL_REPO, CPP2IL_COMMIT])
    run(["git", "-C", src, "checkout", "-q", "--force", CPP2IL_COMMIT])
    run(["git", "-C", src, "apply", PATCH])
    out = os.path.join(work, "libcpp2il")
    run(["dotnet", "build", os.path.join(src, "LibCpp2IL", "LibCpp2IL.csproj"), "-c", "Release", "-f", "net6.0",
         "-p:VersionSuffix=development.1452", "-p:SourceRevisionId=558ddd9", "-p:CheckEolTargetFramework=false",
         "-o", out, "-nologo"])
    run(["git", "-C", src, "checkout", "-q", "--", "."])
    return os.path.join(out, "LibCpp2IL.dll")


def readme():
    return f"""BepInEx for Dawn of War IV (package {PACKAGE_NAME})
=======================================================

This is the official BepInEx {BEPINEX_VERSION} build for Unity IL2CPP games (Windows x64)
with two changes so that it works with Dawn of War IV:

1. BepInEx/core/LibCpp2IL.dll is rebuilt from Cpp2IL commit {CPP2IL_COMMIT[:7]},
   the same version BepInEx {BEPINEX_BUILD} ships, with one line changed:
   the sanity limit on metadata-registration counts goes from 0xC0000 to 0x400000.
   Dawn of War IV has 870,094 generic method specs, so the stock limit rejects it and
   BepInEx stops with "Failed to find code registration or metadata registration".
   The change is in LibCpp2IL-generic-method-limit.patch next to this file.
2. BepInEx/config/BepInEx.cfg sets UnityLogListening = false. With it on, the game
   crashes at startup inside the .NET runtime.

Everything else is byte-for-byte the official zip from builds.bepinex.dev
(SHA-256 {BEPINEX_SHA256}).

Install: drop this zip onto DoW4 Mod Manager, or extract it into the game's DawnOfWar4 folder
(next to DawnOfWar4.exe). The first launch afterwards takes a few minutes and needs internet:
BepInEx downloads Unity's base libraries and generates its files for your game version.

Source code:
  BepInEx        https://github.com/BepInEx/BepInEx (LGPL-2.1)
  Cpp2IL         https://github.com/SamboyCoding/Cpp2IL (MIT), commit {CPP2IL_COMMIT}
  Il2CppInterop  https://github.com/BepInEx/Il2CppInterop (LGPL-3.0)
  UnityDoorstop  https://github.com/NeighTools/UnityDoorstop (LGPL-2.1)
  HarmonyX       https://github.com/BepInEx/HarmonyX (MIT)
  The script that builds this package: https://github.com/NVG-Games/dow4-mod-manager/tree/main/loader
Licence texts are in BepInEx/licenses.
"""


def main(work, out_dir):
    os.makedirs(work, exist_ok=True)
    os.makedirs(out_dir, exist_ok=True)

    official = os.path.join(work, "bepinex-official.zip")
    if not os.path.exists(official) or sha256(official) != BEPINEX_SHA256:
        print("downloading", BEPINEX_URL, flush=True)
        download(BEPINEX_URL, official)
    if sha256(official) != BEPINEX_SHA256:
        sys.exit(f"checksum mismatch for {official}")

    libcpp2il = build_libcpp2il(work)

    licences = {}
    for name, url in LICENCES.items():
        path = os.path.join(work, "licence-" + name)
        if not os.path.exists(path):
            download(url, path)
        licences[name] = open(path, "rb").read()
    licences["Cpp2IL.txt"] = open(os.path.join(work, "cpp2il", "LICENSE"), "rb").read()

    target = os.path.join(out_dir, PACKAGE_NAME + ".zip")
    replaced = False
    with zipfile.ZipFile(official) as src, zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as dst:
        for info in src.infolist():
            if info.is_dir():
                continue
            if info.filename == "BepInEx/core/LibCpp2IL.dll":
                dst.write(libcpp2il, info.filename)
                replaced = True
            else:
                dst.writestr(info, src.read(info))
        dst.writestr("BepInEx/config/BepInEx.cfg", CFG)
        dst.writestr("BepInEx/README-DoW4.txt", readme())
        dst.write(PATCH, "BepInEx/LibCpp2IL-generic-method-limit.patch")
        for name, data in sorted(licences.items()):
            dst.writestr("BepInEx/licenses/" + name, data)
    if not replaced:
        sys.exit("BepInEx/core/LibCpp2IL.dll was not found in the official zip")

    digest = sha256(target)
    with open(target + ".sha256", "w", encoding="ascii", newline="\n") as f:
        f.write(f"{digest}  {os.path.basename(target)}\n")
    print(f"{target}\n{digest}  {os.path.getsize(target)} bytes")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
