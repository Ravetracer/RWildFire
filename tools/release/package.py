#!/usr/bin/env python3
# RWildFire - a fractal flame editor written in Rust
# Copyright (C) 2026 Christian Nielebock
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Builds the ready-to-run release archives:

    dist/RWildFire-<version>-linux-x86_64.tar.gz  rwf-app, rwf-cli, OIDN in lib/ + manual
    dist/RWildFire-<version>-x86_64.AppImage      editor and command line program in one file
    dist/RWildFire-<version>-windows-x86_64.zip   rwf-app.exe, rwf-cli.exe, DLLs + manual
    dist/RWildFire-<version>-macos-arm64.zip      RWildFire.app (Apple silicon)
    dist/RWildFire-<version>-macos-x86_64.zip     RWildFire.app (Intel Macs)

The archives hold the user manual PDF (inside the app bundle on macOS), a README and the license
files; the AppImage carries them inside. Linux users unpack the tar.gz and start rwf-app or
start the AppImage (the editor; "cli" as first argument runs the command line program), Windows users unpack and start rwf-app.exe, macOS users move RWildFire.app to
the Applications folder. Intel Open Image Denoise (the AI denoiser) is included.

    python3 tools/release/package.py                  # Linux and Windows (on Linux)
    python3 tools/release/package.py --only linux     # one platform
    python3 tools/release/package.py --only macos --arch arm64   # on a Mac only
    python3 tools/release/package.py --manual RWildFire-Manual-1.4.0.pdf   # use a built manual
    python3 tools/release/package.py --jobs 8         # build jobs (default: half the cores)

Requirements on the build machine for Linux and Windows (Linux):
- Docker: the Linux binaries are built in Debian 12 (tools/release/linux.Dockerfile), so they
  need glibc 2.35 or newer instead of the build machine's.
- The Rust target x86_64-pc-windows-gnu and mingw-w64 (x86_64-w64-mingw32-gcc, -windres).
- What tools/build_manual.py needs (the manual is rebuilt for the current version).
- Internet access for the OIDN download (tools/fetch_oidn.py) and appimagetool (both SHA-256
  checked; appimagetool is cached in target/release-tools).

Requirements for macOS (a Mac with Xcode command line tools): the Rust target of the
architecture (aarch64-apple-darwin or x86_64-apple-darwin; either builds on both kinds of Mac),
sips, iconutil, codesign and ditto (part of macOS). The app is not signed by Apple, only ad hoc
(Apple silicon runs only signed code); users remove the quarantine flag once (see README).
"""

import argparse
import hashlib
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DIST = ROOT / "dist"
IMAGE = "rwildfire-linux-build"
WIN_TARGET = "x86_64-pc-windows-gnu"
MAC_TARGETS = {"arm64": "aarch64-apple-darwin", "x86_64": "x86_64-apple-darwin"}
APPIMAGETOOL = (
    "https://github.com/AppImage/appimagetool/releases/download/1.9.0/appimagetool-x86_64.AppImage",
    "46fdd785094c7f6e545b61afcfb0f3d98d8eab243f644b4b17698c01d06083d1",
)


def version() -> str:
    text = (ROOT / "Cargo.toml").read_text()
    return re.search(r'\[workspace\.package\][^\[]*?version\s*=\s*"([^"]+)"', text, re.S).group(1)


def run(cmd, **kw):
    print("+", " ".join(str(c) for c in cmd), flush=True)
    subprocess.run(cmd, check=True, **kw)


def build_linux(jobs: int) -> Path:
    run(["docker", "build", "-q", "-t", IMAGE, "-f", str(ROOT / "tools/release/linux.Dockerfile"), str(ROOT / "tools/release")])
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    target = ROOT / "target" / "docker-linux"
    target.mkdir(parents=True, exist_ok=True)
    # Created here so Docker does not create them owned by root.
    for d in ("registry", "git"):
        (cargo_home / d).mkdir(parents=True, exist_ok=True)
    run([
        "docker", "run", "--rm", f"--cpus={jobs}",
        "--user", f"{os.getuid()}:{os.getgid()}",
        "-e", "CARGO_HOME=/cargo", "-e", "HOME=/tmp",
        "-v", f"{cargo_home / 'registry'}:/cargo/registry",
        "-v", f"{cargo_home / 'git'}:/cargo/git",
        "-v", f"{ROOT}:/src", "-v", f"{target}:/target", "-w", "/src",
        IMAGE,
        "cargo", "build", "--release", "--locked", "-j", str(jobs), "--target-dir", "/target", "-p", "rwf-app", "-p", "rwf-cli",
    ])
    return target / "release"


def build_windows(jobs: int) -> Path:
    env = dict(os.environ, RUSTFLAGS="-C target-feature=+crt-static")
    run(["cargo", "build", "--release", "--locked", "-j", str(jobs), "--target", WIN_TARGET, "-p", "rwf-app", "-p", "rwf-cli"], cwd=ROOT, env=env)
    return ROOT / "target" / WIN_TARGET / "release"


def build_macos(jobs: int, arch: str) -> Path:
    target = MAC_TARGETS[arch]
    env = dict(os.environ)
    env.setdefault("MACOSX_DEPLOYMENT_TARGET", "11.0")
    run(["cargo", "build", "--release", "--locked", "-j", str(jobs), "--target", target, "-p", "rwf-app", "-p", "rwf-cli"], cwd=ROOT, env=env)
    return ROOT / "target" / target / "release"


def readme(plat: str, ver: str) -> str:
    if plat == "linux":
        start = f"""Start
-----
Unpack the archive anywhere and start ./rwf-app (from a terminal or a launcher). Nothing needs
to be installed. Keep lib/ next to the programs.

Optional launcher entry (adjust the path in Exec= first, it points to /opt/RWildFire):
  mkdir -p ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps
  cp rwildfire.desktop ~/.local/share/applications/
  cp rwildfire.png ~/.local/share/icons/hicolor/256x256/apps/

The same programs come as a single file, RWildFire-{ver}-x86_64.AppImage (a separate download
on the release page).

Requirements: a 64-bit Linux with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and
later), a graphics driver with Vulkan support (without it RWildFire uses
its much slower CPU renderer), ALSA for sound (dancing flames) and a desktop with
xdg-desktop-portal for the file dialogs (standard on GNOME, KDE, Xfce and most others).

The AI denoiser (Intel Open Image Denoise) is in lib/."""
        cli = "./rwf-cli"
    elif plat == "macos":
        start = """Start
-----
Unpack the archive and move RWildFire.app to the Applications folder.

The app is not signed by Apple (no paid developer account), so macOS puts it in quarantine and
refuses to open it ("RWildFire is damaged" or "cannot be opened"). Remove the quarantine flag
once in the Terminal:

  xattr -dr com.apple.quarantine /Applications/RWildFire.app

If macOS still refuses, sign it locally (ad hoc) and try again:

  codesign --force --deep --sign - /Applications/RWildFire.app

Then start RWildFire from the Applications folder.

Requirements: macOS 11 (Big Sur) or newer. RWildFire-<version>-macos-arm64.zip is for Apple
silicon (M1 and later), RWildFire-<version>-macos-x86_64.zip for Intel Macs. Rendering uses
the GPU through Metal.

The app contains the editor, the command line program, the AI denoiser (Intel Open Image
Denoise, in Contents/Frameworks) and the user manual (Help > User manual (PDF))."""
        cli = "rwf-cli"
    else:
        start = """Start
-----
Unpack the archive anywhere (right-click > Extract all) and double-click rwf-app.exe. Nothing
needs to be installed.

Windows SmartScreen may warn that the app is from an unknown publisher, because it is not
signed. Click "More info", then "Run anyway".

Requirements: Windows 10 or 11 (64 bit) and a graphics card with DirectX 12 or Vulkan support
(without one RWildFire uses its much slower CPU renderer).

The AI denoiser (Intel Open Image Denoise) is in the OpenImageDenoise*.dll and tbb12.dll files
next to the program. Keep them in the same folder as rwf-app.exe."""
        cli = "rwf-cli.exe"
    manual = f"RWildFire-Manual-{ver}.pdf    the user manual (also: Help > User manual (PDF) in the app)\n"
    if plat == "linux":
        contents = (
            "rwf-app                       the editor\n"
            "rwf-cli                       the command line program (rendering, batches, scripts, ...)\n"
            "lib/                          Intel Open Image Denoise (the AI denoiser)\n"
            "rwildfire.desktop, rwildfire.png   launcher entry and icon"
        )
    elif plat == "macos":
        contents = "RWildFire.app                 the editor; Contents/MacOS/rwf-cli is the command line program"
        manual = ""
    else:
        contents = "rwf-app.exe                   the editor\nrwf-cli.exe                   the command line program (rendering, batches, scripts, ...)"
    cli_link = ""
    if plat == "macos":
        cli_link = """The command line program is /Applications/RWildFire.app/Contents/MacOS/rwf-cli. Link it
onto your path once:

  sudo ln -s /Applications/RWildFire.app/Contents/MacOS/rwf-cli /usr/local/bin/rwf-cli

"""
    brew = "\nWith Homebrew (https://brew.sh): brew install ffmpeg" if plat == "macos" else ""
    config = {"linux": "~/.config/rwildfire", "macos": "~/.config/rwildfire", "windows": "%APPDATA%\\rwildfire"}[plat]
    return f"""RWildFire {ver}
{'=' * (10 + len(ver))}

A fractal flame editor and renderer, a port of JWildfire (https://github.com/thargor6/JWildfire)
to Rust with GPU rendering.

{start}

Contents
--------
{contents}
{manual}LICENSE, COPYING, NOTICE      license (LGPL 3.0 or later) and third-party notices
oidn-license/                 license of Intel Open Image Denoise (Apache 2.0)

Optional: video export
----------------------
MP4, MOV and WebM videos are written by ffmpeg (https://ffmpeg.org). Install it and make sure
it is in the PATH; without it, animations can still be saved as PNG frames.{brew}

Command line
------------
{cli_link}Run {cli} without arguments for a summary of its commands; the manual describes them.

Settings
--------
Preferences, your gradients and scripts are stored in {config}.
"""


def appimagetool() -> Path:
    tool = ROOT / "target" / "release-tools" / "appimagetool-x86_64.AppImage"
    if not tool.exists():
        url, sha = APPIMAGETOOL
        print(f"downloading {url}")
        data = urllib.request.urlopen(url).read()
        if hashlib.sha256(data).hexdigest() != sha:
            sys.exit("appimagetool: SHA-256 mismatch")
        tool.parent.mkdir(parents=True, exist_ok=True)
        tool.write_bytes(data)
        tool.chmod(0o755)
    return tool


def build_appimage(bin_dir: Path, ver: str, manual: Path, out: Path) -> Path:
    """AppDir: AppRun, desktop file and icon at the top, programs in usr/bin, OIDN in usr/lib,
    manual and licenses in usr/share/doc/rwildfire."""
    appdir = DIST / "AppDir"
    if appdir.exists():
        shutil.rmtree(appdir)
    (appdir / "usr" / "bin").mkdir(parents=True)
    for b in ("rwf-app", "rwf-cli"):
        shutil.copy2(bin_dir / b, appdir / "usr" / "bin" / b)
        run(["strip", str(appdir / "usr" / "bin" / b)])
    shutil.copy2(ROOT / "tools/release/AppRun", appdir / "AppRun")
    (appdir / "AppRun").chmod(0o755)
    shutil.copy2(ROOT / "tools/release/rwildfire.desktop", appdir / "rwildfire.desktop")
    shutil.copy2(ROOT / "crates/rwf-app/assets/icon.png", appdir / "rwildfire.png")
    run([sys.executable, str(ROOT / "tools/fetch_oidn.py"), "--platform", "linux", "--dest", str(appdir / "usr")])
    doc = appdir / "usr" / "share" / "doc" / "rwildfire"
    doc.mkdir(parents=True)
    shutil.move(str(appdir / "usr" / "oidn-license"), doc / "oidn-license")
    for f in ("LICENSE", "COPYING", "NOTICE"):
        shutil.copy2(ROOT / f, doc / f)
    shutil.copy2(manual, doc / manual.name)
    image = out / f"RWildFire-{ver}-x86_64.AppImage"
    env = dict(os.environ, ARCH="x86_64", APPIMAGE_EXTRACT_AND_RUN="1")
    image.unlink(missing_ok=True)
    run([str(appimagetool()), "--no-appstream", str(appdir), str(image)], env=env)
    shutil.rmtree(appdir)
    print(f"{image} ({image.stat().st_size / 1e6:.0f} MB)")
    return image


def icns(png: Path, dest: Path) -> None:
    """macOS icon from the 256 px PNG (sips and iconutil)."""
    with tempfile.TemporaryDirectory() as t:
        iconset = Path(t) / "RWildFire.iconset"
        iconset.mkdir()
        for size in (16, 32, 64, 128, 256):
            for scale in (1, 2):
                px = size * scale
                if px > 256:
                    continue
                suffix = "" if scale == 1 else "@2x"
                run(["sips", "-z", str(px), str(px), str(png), "--out", str(iconset / f"icon_{size}x{size}{suffix}.png")], stdout=subprocess.DEVNULL)
        run(["iconutil", "-c", "icns", str(iconset), "-o", str(dest)])


def package_macos(bin_dir: Path, ver: str, manual: Path, arch: str) -> Path:
    """RWildFire.app: programs in Contents/MacOS, OIDN in Contents/Frameworks, icon and manual in
    Contents/Resources; ad hoc signed and zipped with ditto (keeps the library symlinks the
    signature covers). README, licenses and the OIDN license next to the app."""
    name = f"RWildFire-{ver}-macos-{arch}"
    stage = DIST / name
    if stage.exists():
        shutil.rmtree(stage)
    contents = stage / "RWildFire.app" / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    for b in ("rwf-app", "rwf-cli"):
        shutil.copy2(bin_dir / b, contents / "MacOS" / b)
    oidn = DIST / f"oidn-macos-{arch}"
    if oidn.exists():
        shutil.rmtree(oidn)
    run([sys.executable, str(ROOT / "tools/fetch_oidn.py"), "--platform", f"macos-{arch}", "--dest", str(oidn)])
    shutil.copytree(oidn / "lib", contents / "Frameworks", symlinks=True)
    shutil.copytree(oidn / "oidn-license", stage / "oidn-license")
    shutil.rmtree(oidn)
    res = contents / "Resources"
    res.mkdir()
    shutil.copy2(manual, res / manual.name)
    icns(ROOT / "crates/rwf-app/assets/icon.png", res / "RWildFire.icns")
    (contents / "Info.plist").write_text((ROOT / "tools/release/Info.plist").read_text().replace("@VERSION@", ver))
    (contents / "PkgInfo").write_text("APPL????")
    # Ad hoc signature: Apple silicon runs only signed code (no developer identity needed).
    run(["codesign", "--force", "--deep", "--sign", "-", str(stage / "RWildFire.app")])
    for f in ("LICENSE", "COPYING", "NOTICE"):
        shutil.copy2(ROOT / f, stage / f)
    (stage / "README.txt").write_text(readme("macos", ver), encoding="utf-8")
    archive = DIST / f"{name}.zip"
    archive.unlink(missing_ok=True)
    run(["ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", str(stage), str(archive)])
    print(f"{archive} ({archive.stat().st_size / 1e6:.0f} MB)")
    return archive


def package(plat: str, bin_dir: Path, ver: str, manual: Path) -> Path:
    name = f"RWildFire-{ver}-{plat}-x86_64"
    stage = DIST / name
    if stage.exists():
        shutil.rmtree(stage)
    stage.mkdir(parents=True)
    if plat == "linux":
        for b in ("rwf-app", "rwf-cli"):
            shutil.copy2(bin_dir / b, stage / b)
            run(["strip", str(stage / b)])
        run([sys.executable, str(ROOT / "tools/fetch_oidn.py"), "--platform", "linux", "--dest", str(stage)])
        desktop = (ROOT / "tools/release/rwildfire.desktop").read_text()
        (stage / "rwildfire.desktop").write_text(desktop.replace("Exec=rwf-app", "Exec=/opt/RWildFire/rwf-app"))
        shutil.copy2(ROOT / "crates/rwf-app/assets/icon.png", stage / "rwildfire.png")
    else:
        for b in ("rwf-app", "rwf-cli"):
            shutil.copy2(bin_dir / f"{b}.exe", stage / f"{b}.exe")
        run([sys.executable, str(ROOT / "tools/fetch_oidn.py"), "--platform", plat, "--dest", str(stage)])
    for f in ("LICENSE", "COPYING", "NOTICE"):
        shutil.copy2(ROOT / f, stage / f)
    shutil.copy2(manual, stage / manual.name)
    text = readme(plat, ver)
    (stage / "README.txt").write_text(text.replace("\n", "\r\n") if plat == "windows" else text, encoding="utf-8")

    if plat == "linux":
        archive = DIST / f"{name}.tar.gz"
        archive.unlink(missing_ok=True)
        with tarfile.open(archive, "w:gz", compresslevel=9) as t:
            t.add(stage, arcname=name)
        print(f"{archive} ({archive.stat().st_size / 1e6:.0f} MB)")
        return archive
    archive = DIST / f"{name}.zip"
    archive.unlink(missing_ok=True)
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for p in sorted(stage.rglob("*")):
            if p.is_dir():
                continue
            info = zipfile.ZipInfo.from_file(p, f"{name}/{p.relative_to(stage).as_posix()}")
            mode = 0o755 if os.access(p, os.X_OK) or p.suffix in (".exe", ".AppImage") else 0o644
            info.external_attr = (stat.S_IFREG | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            with open(p, "rb") as fh:
                z.writestr(info, fh.read(), compresslevel=9)
    print(f"{archive} ({archive.stat().st_size / 1e6:.0f} MB)")
    return archive


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--only", choices=["linux", "windows", "macos"])
    ap.add_argument("--arch", choices=sorted(MAC_TARGETS), help="macOS architecture (default: this Mac's)")
    ap.add_argument("--manual", type=Path, help="an already built manual PDF (default: build it with tools/build_manual.py)")
    ap.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    args = ap.parse_args()
    ver = version()
    if args.only == "macos" and sys.platform != "darwin":
        sys.exit("the macOS package can only be built on a Mac")
    DIST.mkdir(exist_ok=True)
    if args.manual:
        manual = args.manual.resolve()
    else:
        run([sys.executable, str(ROOT / "tools/build_manual.py")])
        manual = ROOT / "docs" / "manual" / "build" / f"RWildFire-Manual-{ver}.pdf"
    if not manual.is_file():
        sys.exit(f"manual not found: {manual}")
    out = []
    if args.only in (None, "linux"):
        bin_dir = build_linux(args.jobs)
        out.append(package("linux", bin_dir, ver, manual))
        out.append(build_appimage(bin_dir, ver, manual, DIST))
    if args.only in (None, "windows"):
        out.append(package("windows", build_windows(args.jobs), ver, manual))
    if args.only == "macos":
        arch = args.arch or ("arm64" if os.uname().machine in ("arm64", "aarch64") else "x86_64")
        out.append(package_macos(build_macos(args.jobs, arch), ver, manual, arch))
    print("\n".join(str(p) for p in out))


if __name__ == "__main__":
    main()
