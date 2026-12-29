#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.txt: Rust libraries (by cargo-about), fonts and dictionaries."""

import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXTS = ROOT / "packaging/licenses"
# Only the files that say who made what under which terms; the data files themselves are not repeated.
NOTICES = [
    "assets/fonts/LICENSES.md",
    "assets/dictionaries/fr/README_dict_fr.txt",
    "assets/dictionaries/fr/README_hyph_fr.txt",
    "assets/dictionaries/fr/README_thes_fr.txt",
    "assets/dictionaries/en/README.txt",
    "assets/dictionaries/en/README_en_US.txt",
    "assets/dictionaries/en/README_en_GB.txt",
    "assets/dictionaries/en/README_hyph_en_US.txt",
    "assets/dictionaries/en/README_hyph_en_GB.txt",
]


def section(title, body):
    return f"\n\n{'=' * 80}\n{title}\n{'=' * 80}\n\n{body.strip()}\n"


def rust_libraries(out):
    listing = out.with_name("rust-licenses.txt")
    subprocess.run(
        [os.environ.get("CARGO_ABOUT", "cargo-about"), "generate", "--offline", "--fail",
         "-c", "packaging/about.toml", "-m", "crates/writer/Cargo.toml",
         "-o", str(listing), "packaging/about.hbs"],
        cwd=ROOT, check=True)
    return listing.read_text(encoding="utf-8")


def write(out):
    out.parent.mkdir(parents=True, exist_ok=True)
    # Offline generation reads the sources of every target.
    subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True)
    parts = ["RustyText is distributed under the MPL-2.0. It includes the works below.\n", rust_libraries(out)]
    # Some dictionary notes are not UTF-8.
    parts += [section(name, (ROOT / name).read_text(encoding="utf-8", errors="replace")) for name in NOTICES]
    parts += [section(path.stem, path.read_text(encoding="utf-8")) for path in sorted(TEXTS.glob("*.txt"))]
    out.write_text("".join(parts), encoding="utf-8")


if __name__ == "__main__":
    write(Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/package/THIRD-PARTY-LICENSES.txt").resolve())
