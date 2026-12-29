#!/usr/bin/env python3
"""Builds RustyText and its installers with cargo-packager.

    packaging/package.py --formats deb,appimage          (Linux)
    packaging/package.py --formats nsis                  (Windows, needs llvm-rc)
    packaging/package.py --formats dmg --target aarch64-apple-darwin

Tools: cargo-packager and cargo-about in the PATH, or named by CARGO_PACKAGER and CARGO_ABOUT.
The packages are written to target/package.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import urllib.request
from pathlib import Path

import licenses

ROOT = Path(__file__).resolve().parent.parent
HERE = ROOT / "packaging"
ICONS = HERE / "icons"
OWNER = "salahgroup <193261174+salahgroup@users.noreply.github.com>"
APPRUN = {
    "x86_64": "f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f",
    "aarch64": "072f17c0895a85c490282fe5395c5007e5fc75da727e553b3b8fb680feb11578",
}
ASSOCIATIONS = [
    ("odt", "application/vnd.oasis.opendocument.text", "OpenDocument Text", "editor"),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "Word Document", "editor"),
    ("doc", "application/msword", "Word 97-2003 Document", "viewer"),
    ("rtf", "application/rtf", "Rich Text Document", "editor"),
]


def host():
    text = subprocess.run(["rustc", "-vV"], capture_output=True, text=True, check=True).stdout
    return next(line.split()[1] for line in text.splitlines() if line.startswith("host:"))


def workspace_version():
    # No tomllib: the Python of Ubuntu 22.04 does not have it.
    manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    found = re.search(r'^\[workspace\.package\][^\[]*?^version = "([^"]+)"', manifest, re.M)
    if not found:
        raise SystemExit("no workspace version in Cargo.toml")
    return found.group(1)


def crate_names():
    """Package and program of the application, read so that renaming them does not break this script."""
    manifest = (ROOT / "crates/writer/Cargo.toml").read_text(encoding="utf-8")
    package = re.search(r'^\[package\][^\[]*?^name = "([^"]+)"', manifest, re.M)
    program = re.search(r'^\[\[bin\]\][^\[]*?^name = "([^"]+)"', manifest, re.M)
    if not package or not program:
        raise SystemExit("no package or program name in crates/writer/Cargo.toml")
    return package.group(1), program.group(1)


def windows_link_args(target, version, work):
    """Icon, version and no console window, without touching the application."""
    numbers = ",".join((version.split("-")[0].split(".") + ["0"])[:4])
    source = (HERE / "windows/rustytext.rc").read_text(encoding="utf-8")
    source = source.replace("VERSION_COMMAS", numbers).replace("VERSION_STRING", f'"{version}"')
    source = source.replace("../icons/rustytext.ico", (ICONS / "rustytext.ico").as_posix())
    script = work / "rustytext.rc"
    script.write_text(source, encoding="utf-8")
    if target.endswith("msvc"):
        compiler = shutil.which("llvm-rc") or shutil.which("rc")
        if not compiler:
            raise SystemExit("llvm-rc or rc is needed to give rustytext.exe its icon")
        resource = work / "rustytext.res"
        subprocess.run([compiler, "/fo", str(resource), str(script)], check=True)
        args = [str(resource), "/SUBSYSTEM:WINDOWS", "/ENTRY:mainCRTStartup"]
    else:
        resource = work / "rustytext.res.o"
        subprocess.run([f"{target.split('-')[0]}-w64-mingw32-windres", str(script), str(resource)], check=True)
        args = [str(resource), "-mwindows"]
    return [part for arg in args for part in ("-C", f"link-arg={arg}")]


def build(target, version, work):
    package, program = crate_names()
    link = windows_link_args(target, version, work) if "windows" in target else []
    command = ["cargo", "rustc", "--locked", "--profile", "dist", "--target", target, "-p", package, "--bin", program]
    subprocess.run(command + (["--"] + link if link else []), cwd=ROOT, check=True)
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    return target_dir / target / "dist"


def seed_apprun(target):
    """cargo-packager saves AppRun as 0744, which appimagetool now refuses; it keeps a file already there."""
    arch = target.split("-")[0]
    cache = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / ".cargo-packager/AppImage"
    path = cache / f"AppRun-{arch}"
    if not path.exists():
        url = f"https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-{arch}"
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != APPRUN[arch]:
            raise SystemExit(f"unexpected content at {url}")
        cache.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    path.chmod(0o755)


def configuration(target, version, binaries, out, notices):
    icons = [str(ICONS / f"png/rustytext/{size}.png") for size in (16, 24, 32, 48, 64, 128, 256, 512)]
    windows = "windows" in target
    program = crate_names()[1]
    binary = f"{program}.exe" if windows else program
    return {
        "productName": "RustyText",
        "version": version,
        "identifier": "io.github.salahgroup.rustytext",
        "description": "Word processor written in Rust",
        "longDescription": "RustyText opens and saves OpenDocument, Word, RTF, HTML and Markdown documents.",
        "homepage": "https://github.com/salahgroup/RustyText",
        "authors": [OWNER],
        "publisher": "RustyText",
        "copyright": "RustyText contributors, MPL-2.0",
        "category": "Productivity",
        "licenseFile": str(ROOT / "LICENSE"),
        "binaries": [{"path": binary, "main": True}],
        "binariesDir": str(binaries),
        "outDir": str(out),
        "targetTriple": target,
        "icons": icons + [str(ICONS / "rustytext.ico"), str(ICONS / "rustytext.icns")],
        "resources": [{"src": str(notices), "target": "THIRD-PARTY-LICENSES.txt"},
                      {"src": str(ROOT / "LICENSE"), "target": "LICENSE"}],
        "fileAssociations": [
            {"extensions": [ext], "mimeType": mime, "description": label, "name": f"RustyText.{ext}", "role": role}
            for ext, mime, label, role in ASSOCIATIONS
        ],
        "deb": {
            "packageName": "rustytext",
            "section": "editors",
            # The window system and OpenGL libraries are loaded at run time, so nothing finds them for us.
            "depends": ["libc6", "libgcc-s1", "libdbus-1-3", "libegl1", "libgl1", "libwayland-client0",
                        "libwayland-egl1", "libx11-6", "libx11-xcb1", "libxcursor1", "libxi6", "libxkbcommon0",
                        "libxkbcommon-x11-0", "libxrender1"],
            "desktopTemplate": str(HERE / "linux/rustytext.desktop"),
            "files": {str(notices): "usr/share/doc/rustytext/copyright"},
        },
        "macos": {"minimumSystemVersion": "11.0"},
        "nsis": {"installerIcon": str(ICONS / "rustytext.ico"), "languages": ["English", "French"]},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--formats", required=True, help="deb, appimage, nsis, dmg; separated by commas")
    parser.add_argument("--target", default=None, help="Rust target, the host by default")
    parser.add_argument("--check-tag", help="fail unless this tag is v followed by the version")
    parser.add_argument("--no-build", action="store_true", help="package the program already built")
    args = parser.parse_args()
    target = args.target or host()
    version = workspace_version()
    if args.check_tag and args.check_tag != f"v{version}":
        raise SystemExit(f"tag {args.check_tag} does not match version {version} of Cargo.toml")
    work = ROOT / "target/package"
    work.mkdir(parents=True, exist_ok=True)
    notices = work / "THIRD-PARTY-LICENSES.txt"
    licenses.write(notices)
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()
    binaries = target_dir / target / "dist" if args.no_build else build(target, version, work)
    # Given as text: cargo-packager 0.11.8 fails on an absolute path to a configuration file.
    config = json.dumps(configuration(target, version, binaries, work, notices))
    packager = os.environ.get("CARGO_PACKAGER", "cargo-packager")
    # The tools that make the AppImage are AppImages too: this spares them the need for FUSE.
    os.environ["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    if "appimage" in args.formats:
        seed_apprun(target)
    subprocess.run([packager, "--config", config, "--formats", args.formats], cwd=ROOT, check=True)


if __name__ == "__main__":
    main()
