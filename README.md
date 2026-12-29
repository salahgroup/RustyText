![RustyText](packaging/icons/banner.png)

[![Licence: MPL-2.0](https://img.shields.io/badge/licence-MPL--2.0-blue)](LICENSE)
![Rust 1.96+](https://img.shields.io/badge/rust-1.96%2B-orange)

RustyText is a word processor written in Rust, for Linux, Windows, macOS and the web browser.

> **A single release of an archived project.** RustyText 0.1.0 is published once and is **not maintained**:
> no fixes, no support, no further versions. Anyone may fork it and take it further under the MPL-2.0.
>
> It is an early version. Keep a copy of any document that matters before you save over it.

![A report with title, headings, list and table](packaging/screenshots/light.png)

![The same document in the dark theme](packaging/screenshots/dark.png)

## What it does

- Character and paragraph formatting, styles, lists, tables, pictures, links, comments and footnotes.
- Pages with headers and footers, a document outline, find and replace.
- Spell checking in French and English.
- PDF export.
- Interface in French and English, light and dark themes.

## File formats

| Format | Open | Save | Limits |
|---|---|---|---|
| Word (`.docx`, `.docm`, `.dotx`) | yes | yes | Macros are kept in `.docm` and never run; they are dropped when saving as `.docx`. |
| OpenDocument text (`.odt`) | yes | yes | What the program does not know may be lost on saving. |
| Flat OpenDocument (`.fodt`) | yes | no | Saved as `.odt`. |
| Word 97-2003 (`.doc`) | yes | no | Saved as `.docx`. |
| Rich Text (`.rtf`) | yes | yes | Not everything is kept. |
| HTML, Markdown, plain text | yes | yes | These formats cannot hold the page layout. |
| PDF | no | export | |

## Compared with LibreOffice

LibreOffice is a complete, mature office suite. RustyText only edits text documents and does much less.

### Likeness

110 test documents (55 `.docx`, 55 `.odt`), LibreOffice 26.8 as the reference, notes out of 100. The notes compare
text, line breaks, positions and pictures; they are made by `crates/fidelity`. The documents are our own and were
used during development, so expect lower notes on yours: see the second table.

| | all | `.docx` | `.odt` | command |
|---|---|---|---|---|
| Rendering compared with LibreOffice's | 94.01 | 95.07 | 92.94 | `cargo run --release -p rt-fidelity` |
| Open, save, reopen in LibreOffice: RustyText | 96.26 | 99.42 | 93.09 | `cargo run --release -p rt-fidelity -- --roundtrip` |
| The same, saved by LibreOffice itself | 95.94 | 91.89 | 100.00 | add `--engine libreoffice` |

The 77 text templates shipped with LibreOffice, each as `.odt` and as `.docx` saved by LibreOffice (154 documents, not
in this repository), were kept aside until the end. The first note is the fairest guess for a document the program has
never met; common causes found in these templates were then corrected.

| | all | `.docx` | `.odt` |
|---|---|---|---|
| Rendering, first time seen | 65.85 | 62.99 | 68.70 |
| Rendering, this release | 87.40 | 89.33 | 85.47 |
| Open, save, reopen: RustyText | 98.30 | 99.48 | 97.11 |
| The same, saved by LibreOffice itself | 100.00 | 99.99 | 100.00 |

Notes move by a few points with the fonts installed, most of all for right-to-left text.

### Speed and memory

Conversion from `.docx` by the command line, built with the `dist` profile, on a 6-core Linux virtual machine.
Time in seconds and peak memory (Pss, child processes included). LibreOffice 26.8, started for the run or already
running. Each figure comes from 5 alternated rounds for the first three lines, 3 for the next three, 1 for the last.

| Case | RustyText | LibreOffice started | LibreOffice running |
|---|---|---|---|
| 1-page letter to PDF | 0.03 s, 13 MB | 1.35 s, 148 MB | 0.11 s, 219 MB |
| 49 pages to PDF | 0.34 s, 31 MB | 3.30 s, 178 MB | 2.50 s, 278 MB |
| 386 pages to PDF | 2.8 s, 161 MB | 13.1 s, 225 MB | 17.1 s, 318 MB |
| 66 pages of tables to PDF | 0.53 s, 59 MB | 4.60 s, 198 MB | 4.29 s, 291 MB |
| 40 pages of pictures to PDF | 4.8 s, 302 MB | 7.4 s, 269 MB | 5.4 s, 358 MB |
| 200 small files to PDF | 3.4 s, 14 MB | 20.8 s, 149 MB | 22.3 s, 223 MB |
| 1450 pages to PDF | 12.2 s, **567 MB** | 56.5 s, 437 MB | 74.5 s, 458 MB |

RustyText is **not** better everywhere. Only opening a long document, without converting it, is slower than in a
running LibreOffice: 2.2 s against 1.1 s for 386 pages (148 MB against 228), and 7.6 s against 4.1 s for 1450 pages
(528 MB against 265). The window of the application was not timed.

```
cargo build --profile dist -p rt-cli
cargo run --release -p rt-fidelity --bin speed -- --cli target/dist/rustytext-cli
```

## Known defects

- **Never tried with Microsoft Word.** The `.docx` files written are checked against the public schemas and with LibreOffice only.
- Right-to-left text in `.odt` files is often laid out unlike LibreOffice (notes 23 to 42 on the three test files).
- Justified text beside floating pictures, long multi-column pages and some theses break lines elsewhere than LibreOffice,
  which moves page breaks (test notes 58 to 85).
- Gradients are drawn, and saved, as one plain colour.
- The margin around a picture placed in a line is not kept.
- SVM pictures of old OpenDocument files show as grey boxes.
- Saving `.odt` loses more than LibreOffice does (see the table above).
- Password-protected files are not opened.
- The Windows and macOS packages are built by GitHub Actions and were never tried on those systems. No package is signed.
- Five libraries used indirectly are no longer maintained by their authors (`rustybuzz`, `ttf-parser`, `zvariant`,
  `zvariant_derive`, `zbus_names`). No known vulnerability on 2026-12-29.
- The web version was tried only in a headless Chrome (start, type, save); it downloads 25 MB (13 MB with gzip).
  Saving there shows a plain download link.

## Install

Packages are built for each version tag and attached to the release:

| System | File |
|---|---|
| Linux (x86-64, ARM64) | `.AppImage` or `.deb` |
| Windows (x86-64) | `-setup.exe` |
| macOS (Apple silicon, Intel) | `.dmg` |
| Web server | `rustytext-web-<version>.tar.gz` |

The packages are not signed, so Windows and macOS warn before the first start.
A platform missing from the release is one whose build failed.

## Build

With Rust 1.96 or later:

```
cargo run --release --bin rustytext     # the application
packaging/web.sh                        # the web version, in target/web
```

Tests, tools and packages: [BUILDING.md](BUILDING.md).

## Architecture

| Directory in `crates/` | Role |
|---|---|
| `core`, `document`, `scene` | shared types: units, document model, what is drawn |
| `fonts`, `layout` | fonts, line breaking, pages |
| `render`, `pdf` | pixels, PDF |
| `odf`, `docx`, `textformats`, `files` | reading and writing files |
| `editor` | commands, undo |
| `language` | spelling, hyphenation |
| `writer`, `cli` | the application, the command line |
| `fidelity` | comparison with LibreOffice |

## Licence

[MPL-2.0](LICENSE). The fonts and dictionaries in `assets/` keep their own licences; every package carries `THIRD-PARTY-LICENSES.txt`.
Some dictionaries are under the LGPL or GPL; their texts are included.

RustyText is not affiliated with or endorsed by Microsoft, The Document Foundation or the Rust Foundation.
Word is a trademark of Microsoft; LibreOffice is a trademark of The Document Foundation; Rust is a trademark of the Rust Foundation.
